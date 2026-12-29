//! The setup panels (`/huragok setup`, D3: kept, as the way staff manage the bot from Discord): Discord's own
//! pickers for channels, roles and people, switches for what the bot does, each change written at once to the same
//! rows the GUI edits (the `discord` settings, `discord_kinds`, `server_feeds`), so two editors share one store and
//! no file. Faculty alone may use them, asked at every press.
//!
//! Every panel is drawn from what's stored, and its custom_ids say all there is to know (`huragok:s:<page>…`): a
//! panel left open from before a restart still works (the Python version's had to say it had closed), and every
//! press redraws the panel in place. One exception: **someone made faculty asks an extra confirm** (D24: the most
//! powerful rank anyone but the host can give), and who was picked waits for the Yes in memory; after a restart the
//! Yes says to pick them again.
//!
//! **Event rules** (E9 stage 6, P20): the rules' editor for faculty, its pages in `rules_editor`.
//!
//! **Commands** (decided 3 December 2026): who may use each command, in game and here, changed from Discord by
//! faculty away from the host's machine, under D47 (`vergil::rank::may_change`: faculty or above, at least the rank
//! the command is set to now, never above their own; only the host switches one off or on again). The same rows the
//! window and `huragok commands` change (`command_ranks`), planned by Vergil's own `RankChange` so both say the same.

use serde_json::{Value, json};
use vergil::Rank;

use crate::bot::{Bot, Cx};
use crate::clean::{clean, cut};
use crate::model::Interaction;
use crate::store;

/// The channels by what happens in them, and what each is for.
pub const CHANNELS: [(&str, &str); 8] = [
    ("staff", "tickets: what Vergil did, and who to keep an eye on"),
    ("logs", "the record of what people did"),
    ("alerts", "tickets: what's wrong with the servers now (unset: staff)"),
    ("reports", "tickets: people asking staff for something (unset: staff)"),
    ("appeals", "tickets: people appealing what's against them (unset: reports)"),
    ("huragok-logs", "the record of what Vergil and the Superintendent did (unset: logs)"),
    ("status", "the server cards and nothing else"),
    ("info", "news: restarts planned, the Contact button"),
];

/// What can be switched on: its setting, its name, and what it does. Every switch in the defaults, and nothing else.
pub const FEATURES: [(&str, &str, &str); 32] = [
    ("feed.moderation.enabled", "Moderation feed", "A card for each mute, kick and ban staff give, in logs. Its buttons still work"),
    ("feed.vergil.enabled", "Vergil's feed", "A ticket for each strike from the word list, to acknowledge or undo, and for each word or name of a list that only reports, to decide"),
    ("feed.alerts.enabled", "Alerts", "A ticket when a server or its game crashes, hangs or can't start, which closes itself when it's back"),
    ("feed.calls.enabled", "Calls for an admin", "A ticket when a player types !calladmin"),
    ("feed.findings.enabled", "Findings", "A ticket for each finding of Vergil's, with the chat around it: calls for staff and accusations in chat, kick votes, kill bursts and rates, the anti-cheat"),
    ("feed.requests.enabled", "Requests (probation)", "A ticket for a probationary moderator's request, to confirm or deny"),
    ("feed.watch.enabled", "Watch list", "A ticket when someone flagged, or just kicked, or banned elsewhere joins"),
    ("feed.votes.enabled", "Votes", "A line for each vote, in logs"),
    ("feed.joins.enabled", "Joins", "A line for each join and leave, in logs"),
    ("feed.servers.enabled", "Server events", "A line when a server starts, stops or restarts; news of restarts planned in info"),
    ("feed.audit.enabled", "Audit log", "A line for what staff change or run from Discord"),
    ("commands.enabled", "Slash commands", "/kick, /whois and every other in-game command in Discord, with /server, /status, /ticket and /case"),
    ("notes.enabled", "Notes and flags", "/note and /flag: what staff write down about a player, shown on their cards"),
    ("reports.enabled", "Reports", "/report and right-click a message: a ticket for staff"),
    ("appeals.enabled", "Appeals", "/appeal: a ticket staff can lift, shorten or deny, and the person's told"),
    ("contact.enabled", "Contact staff", "A button anyone can press to open a private thread with staff"),
    ("link.enabled", "Linking", "!link in game and /link here: a player's stats show under their name in this Discord"),
    ("roles.sync", "Rank roles", "A linked member wears the role of their rank in Huragok, and only Huragok gives those roles: one given by hand is taken off"),
    ("status.board.enabled", "Status board", "A live card per server, for everyone: who's on, what's playing"),
    ("status.presence.enabled", "Status line", "What the bot's status line says"),
    ("personas.enabled", "Parts", "Each post says which part speaks for it, the Superintendent, Vergil or Huragok, with its face and colour"),
    ("feed.games.enabled", "Games", "A post when a game ends with at least min_players on, its Carnage Report with the kill feed and film; starts too, once games-started posts in Messages"),
    ("stats.enabled", "Stats", "/stats: a player's service record, and /leaderboard: the best at anything the servers count"),
    ("leaderboards.enabled", "Leaderboards", "Boards kept in a channel, brought up to date as games are reported, with Red against Blue"),
    ("sides.enabled", "Sides", "!side or /side red or blue, for members and up: put on that team as a round is played, never emptying a team"),
    ("status.seeding.enabled", "Seeding pings", "A post in info when a server has a few on and could use players"),
    ("notify.enabled", "/notify", "/notify: anyone can ask to be pinged when a server reaches so many players, or a game type starts"),
    ("status.bio.enabled", "Bio", "What the bot's bio says"),
    ("status.nickname.enabled", "Nickname", "The bot's nickname shows the player count"),
    ("status.channel_names.enabled", "Channel names", "A channel's name shows a count"),
    ("status.topics.enabled", "Channel topics", "A channel's topic shows a count"),
    ("status.voice_status.enabled", "Voice status", "A voice channel's status shows a count"),
];

/// How many switches a page of the panel holds: four rows of five, the fifth row its buttons.
const FEATURES_A_PAGE: usize = 20;

/// Who gets told: the messages that matter enough to set in one place, what they're about and their lines. One pick
/// sets who every line of a group pings.
pub const TOLD: [(&str, &[&str]); 11] = [
    ("A server in trouble", &["alerts-crashed", "alerts-faulted", "alerts-hung", "alerts-start-failed"]),
    ("A player calling for an admin", &["calls-called"]),
    ("A report", &["reports-made", "reports-message"]),
    ("Many reports of one player", &["reports-many"]),
    ("Someone opening a thread with staff", &["contact-opened"]),
    ("An appeal", &["appeals-made"]),
    ("A probationary moderator's request", &["requests-asked"]),
    ("A strike from Vergil", &["vergil-strike"]),
    ("A word or a name for staff to decide", &["vergil-heard", "vergil-name-asked"]),
    ("A finding of Vergil's", &["findings-call", "findings-accusation", "findings-kick-votes", "findings-kill-burst", "findings-kill-rate", "findings-anti-cheat"]),
    ("A server needing players", &["seeding-wanted"]),
];

/// How many groups a page of "who gets told" holds: four pickers, the fifth row its buttons.
const TOLD_A_PAGE: usize = 4;

/// What a first install is best off starting with: what staff need, and nothing that posts in public.
pub const RECOMMENDED: [&str; 9] = [
    "feed.moderation.enabled",
    "feed.vergil.enabled",
    "feed.alerts.enabled",
    "feed.calls.enabled",
    "feed.findings.enabled",
    "feed.requests.enabled",
    "feed.audit.enabled",
    "commands.enabled",
    "notes.enabled",
];

/// Every command whose rank can be set, in the order the window lists them: (key, as people read it, what it does,
/// its own default). The in-game commands, the bot's typed in game, then Discord's own.
fn command_entries() -> Vec<(String, String, String, Rank)> {
    let game = vergil::command::COMMANDS.iter().filter(|c| c.later.is_none()).map(|c| (c.name, c.help, c.rank));
    let bot = crate::bot::BOT_COMMANDS.iter().map(|c| (c.name, c.help, c.rank));
    let own = vergil::command::DISCORD_OWN.iter().map(|d| (d.key, d.help, d.rank));
    game.chain(bot).chain(own).map(|(key, help, rank)| (key.to_owned(), vergil::command::shown_command("!", key), help.to_owned(), rank)).collect()
}

/// Who may use a command, in words: "admins and up", "everyone", "nobody: switched off".
fn needs_said(needs: vergil::rank::Needs) -> String {
    match needs {
        vergil::rank::Needs::Off => "nobody: switched off".to_owned(),
        vergil::rank::Needs::Rank(Rank::Player) => "everyone".to_owned(),
        vergil::rank::Needs::Rank(Rank::Host) => "the host".to_owned(),
        vergil::rank::Needs::Rank(rank) => format!("{} and up", rank.plural()),
    }
}

/// How many commands a select holds (Discord's most), and how many selects the page has (four, the fifth row its
/// buttons): 100 commands at most.
const COMMANDS_A_PICK: usize = 25;

fn button(label: &str, id: &str, style: u8) -> Value {
    json!({"type": 2, "style": style, "label": cut(label, 80), "custom_id": cut(id, 100)})
}

fn row(items: Vec<Value>) -> Value {
    json!({"type": 1, "components": items})
}

impl Bot {
    /// A panel, drawn from what's stored.
    pub(crate) fn panel(&self, cx: &Cx<'_>, page: &str) -> Value {
        let colour = 0x5865F2;
        let back = || button("Back", "huragok:s:home", 2);
        match page {
            "channels" | "channels2" => {
                let (from, to) = if page == "channels" { (0, 4) } else { (4, 8) };
                let mut lines = Vec::new();
                let mut rows = Vec::new();
                for (key, what) in &CHANNELS[from..to] {
                    let set = self.settings.text(&format!("channels.{key}"));
                    let shown = self.facts.find_channel(&set).and_then(|c| c.name.clone()).map(|n| format!("#{}", clean(&n))).unwrap_or_else(|| if set.is_empty() { "not set".to_owned() } else { clean(&set) });
                    lines.push(format!("**{key}**: {shown}. {what}{}", self.verdict(key, &set)));
                    let mut select = json!({"type": 8, "custom_id": format!("huragok:s:{page}:set:channels.{key}"), "placeholder": format!("{key}: pick a channel"), "channel_types": [0, 5], "min_values": 0, "max_values": 1});
                    if set.bytes().all(|b| b.is_ascii_digit()) && !set.is_empty() {
                        select["default_values"] = json!([{"id": set, "type": "channel"}]);
                    }
                    rows.push(row(vec![select]));
                }
                let other = if page == "channels" { "channels2" } else { "channels" };
                rows.push(row(vec![back(), button(if page == "channels" { "More channels" } else { "The first four" }, &format!("huragok:s:{other}"), 2)]));
                json!({"embeds": [{"title": "Channels", "description": lines.join("\n"), "color": colour}], "components": rows})
            }
            "ranks" => {
                let mut lines = vec!["Which of your roles are which of Huragok's ranks: nothing counts until it's here. A Discord's own admins aren't the servers' admins.".to_owned()];
                let mut rows = Vec::new();
                for (rank, key) in [(Rank::Admin, "admin"), (Rank::Moderator, "moderator"), (Rank::Probationary, "probationary_moderator"), (Rank::Member, "member")] {
                    let roles = self.settings.list(&format!("ranks.{key}"));
                    let shown: Vec<String> = roles.iter().map(|r| self.facts.find_role(r).map_or_else(|| clean(r), |role| format!("@{}", clean(&role.name)))).collect();
                    lines.push(format!("**{}**: {}", rank.plural(), if shown.is_empty() { "none".to_owned() } else { shown.join(", ") }));
                    let defaults: Vec<Value> = roles.iter().filter(|r| r.bytes().all(|b| b.is_ascii_digit())).map(|r| json!({"id": r, "type": "role"})).collect();
                    let mut select = json!({"type": 6, "custom_id": format!("huragok:s:ranks:set:ranks.{key}"), "placeholder": format!("{}: pick their roles", rank.plural()), "min_values": 0, "max_values": 5});
                    if !defaults.is_empty() {
                        select["default_values"] = json!(defaults);
                    }
                    rows.push(row(vec![select]));
                }
                rows.push(row(vec![back(), button("Faculty", "huragok:s:faculty", 2)]));
                json!({"embeds": [{"title": "Ranks", "description": lines.join("\n"), "color": colour}], "components": rows})
            }
            "faculty" => {
                let faculty = self.settings.list("ranks.faculty");
                let defaults: Vec<Value> = faculty.iter().map(|f| json!({"id": f, "type": "user"})).collect();
                let mut select = json!({"type": 5, "custom_id": "huragok:s:faculty:set:ranks.faculty", "placeholder": "Faculty: people, never a role", "min_values": 1, "max_values": 10});
                if !defaults.is_empty() {
                    select["default_values"] = json!(defaults);
                }
                let text = format!("Faculty can do anything here, and set the bot up. They're people, by their account: {}.", faculty.iter().map(|f| format!("<@{f}>")).collect::<Vec<_>>().join(", "));
                json!({"embeds": [{"title": "Faculty", "description": text, "color": colour}], "components": [row(vec![select]), row(vec![back()])]})
            }
            "features" | "features2" => {
                let shown = if page == "features" { &FEATURES[..FEATURES_A_PAGE] } else { &FEATURES[FEATURES_A_PAGE..] };
                let mut rows: Vec<Value> = shown
                    .chunks(5)
                    .take(4)
                    .map(|chunk| row(chunk.iter().map(|(key, title, _)| {
                        let on = self.settings.on(key);
                        button(&format!("{title}: {}", if on { "on" } else { "off" }), &format!("huragok:s:{page}:toggle:{key}"), if on { 3 } else { 2 })
                    }).collect()))
                    .collect();
                let mut last = vec![back()];
                if page == "features" {
                    last.push(button("Recommended", "huragok:s:features:recommended", 1));
                    last.push(button("More switches", "huragok:s:features2", 2));
                } else {
                    last.push(button("The first switches", "huragok:s:features", 2));
                }
                rows.push(row(last));
                let mut lines = vec!["Each switch takes effect at once. Recommended turns on what staff need, and nothing that posts in public.".to_owned()];
                lines.extend(shown.iter().map(|(key, title, what)| format!("**{title}** ({}): {what}", if self.settings.on(key) { "on" } else { "off" })));
                json!({"embeds": [{"title": "What it does", "description": cut(&lines.join("\n"), 4000), "color": colour}], "components": rows})
            }
            "feeds" => {
                let feeds = crate::serverfeed::feeds(cx.db);
                let mut lines = vec!["A channel for each server, showing it as if you were in the game: chat, joins, games, votes, moderation. It's for watching: typing there does nothing.".to_owned()];
                let mut rows = Vec::new();
                for server in self.servers.values().take(4) {
                    let set = feeds.iter().find(|(s, _, _)| *s == server.id).map(|(_, c, _)| c.clone()).unwrap_or_default();
                    let shown = self.facts.find_channel(&set).and_then(|c| c.name.clone()).map(|n| format!("#{}", clean(&n))).unwrap_or_else(|| "none".to_owned());
                    lines.push(format!("**{}**: {shown}", clean(&server.name)));
                    let mut select = json!({"type": 8, "custom_id": format!("huragok:s:feeds:feed:{}", server.id), "placeholder": cut(&format!("{}: pick its channel", server.name), 150), "channel_types": [0], "min_values": 0, "max_values": 1});
                    if !set.is_empty() && set.bytes().all(|b| b.is_ascii_digit()) {
                        select["default_values"] = json!([{"id": set, "type": "channel"}]);
                    }
                    rows.push(row(vec![select]));
                }
                rows.push(row(vec![back()]));
                json!({"embeds": [{"title": "Server feeds", "description": lines.join("\n"), "color": colour}], "components": rows})
            }
            "commands" => {
                let set = vergil::Book::new(cx.db).command_ranks().unwrap_or_default();
                let entries = command_entries();
                let mut rows: Vec<Value> = entries
                    .chunks(COMMANDS_A_PICK)
                    .take(4)
                    .enumerate()
                    .map(|(at, chunk)| {
                        let options: Vec<Value> = chunk
                            .iter()
                            .map(|(key, shown, help, default)| {
                                let now = set.get(key).copied().unwrap_or(vergil::rank::Needs::Rank(*default));
                                let mark = if set.get(key).is_some_and(|s| *s != vergil::rank::Needs::Rank(*default)) { " (changed)" } else { "" };
                                json!({"label": cut(&format!("{shown}: {}{mark}", now.word()), 100), "value": key, "description": cut(help, 100)})
                            })
                            .collect();
                        let first = chunk.first().map_or_else(String::new, |c| c.1.clone());
                        let last = chunk.last().map_or_else(String::new, |c| c.1.clone());
                        row(vec![json!({"type": 3, "custom_id": format!("huragok:s:commands:pick:{at}"), "placeholder": cut(&format!("{first} … {last}: pick one to change"), 150), "options": options})])
                    })
                    .collect();
                rows.push(row(vec![back()]));
                let text = "Who may use each command, in game and here: each its own rank, none shared. Pick one to change it.\n\n\
                            Faculty change a command set at or below their own rank, and never above it; only the host switches one off or on again. \
                            Huragok's window and `huragok commands` change the same.";
                json!({"embeds": [{"title": "Commands", "description": text, "color": colour}], "components": rows})
            }
            "tickets" => {
                let when = self.settings.text("tickets.when_closed");
                // Who closes one is a row of the commands' ranks now (`/ticket-close`, decided 3 December 2026)
                let rank = crate::ranks::own_needs(cx.db, "/ticket-close").map_or_else(|| "nobody: switched off".to_owned(), |r| format!("{} and up", r.plural()));
                let choice = |key: &str, now: &str, options: &[(&str, &str)]| {
                    let options: Vec<Value> = options.iter().map(|(value, label)| json!({"label": label, "value": value, "default": *value == now})).collect();
                    row(vec![json!({"type": 3, "custom_id": format!("huragok:s:tickets:set:{key}"), "options": options, "min_values": 1, "max_values": 1})])
                };
                let threads = self.settings.get("tickets.threads").as_bool().unwrap_or(true);
                let text = format!(
                    "**When a ticket's finished**: {when}\n**Who can close one**: {rank} (`/ticket-close` on the Commands page)\n**Stale after**: {} days\n**Discuss button**: {}",
                    self.settings.number("tickets.stale_after_days"),
                    if threads { "on" } else { "off" }
                );
                json!({"embeds": [{"title": "Tickets", "description": text, "color": colour}], "components": [
                    choice("tickets.when_closed", &when, &[("move", "Move it to its log channel"), ("stay", "It stays where it is"), ("thread", "A thread of its own, locked when it's done")]),
                    row(vec![back(), button(&format!("Discuss button: {}", if threads { "on" } else { "off" }), "huragok:s:tickets:toggle:tickets.threads", 2), button("Stale after…", "huragok:s:tickets:ask:tickets.stale_after_days", 2)])
                ]})
            }
            "messages" => {
                // A pick of 25 a row, four rows and Back (Discord's five): every kind there is, 100 at most (85 now;
                // three rows left votes-* and watch-* out, audit 2026-12-07, C10)
                let kinds: Vec<&String> = self.settings.kinds().keys().collect();
                let mut rows: Vec<Value> = kinds
                    .chunks(25)
                    .take(4)
                    .enumerate()
                    .map(|(n, some)| {
                        let options: Vec<Value> = some.iter().map(|k| json!({"label": cut(k, 100), "value": cut(k, 100)})).collect();
                        let placeholder = if n == 0 { "Pick a message to change" } else { "…or one of these" };
                        row(vec![json!({"type": 3, "custom_id": format!("huragok:s:messages:pick:{}", n + 1), "placeholder": placeholder, "options": options})])
                    })
                    .collect();
                rows.push(row(vec![back()]));
                json!({"embeds": [{"title": "Messages", "description": "Every kind of message the bot posts: where it goes, who it pings, whether it posts at all.", "color": colour}], "components": rows})
            }
            kind if kind.starts_with("kind=") => {
                let kind = &kind[5..];
                let line = self.settings.kind(kind);
                let mut channel = json!({"type": 8, "custom_id": cut(&format!("huragok:s:kind={kind}:channel"), 100), "placeholder": "Where it goes: pick a channel", "channel_types": [0, 5], "min_values": 0, "max_values": 1});
                if line.channel.bytes().all(|b| b.is_ascii_digit()) && !line.channel.is_empty() {
                    channel["default_values"] = json!([{"id": line.channel, "type": "channel"}]);
                }
                let pinged: Vec<Value> = line.ping.iter().filter_map(|p| self.pinged_role(p)).map(|r| json!({"id": r.id, "type": "role"})).collect();
                let mut ping = json!({"type": 6, "custom_id": cut(&format!("huragok:s:kind={kind}:ping"), 100), "placeholder": "Who it pings", "min_values": 0, "max_values": 5});
                if !pinged.is_empty() {
                    ping["default_values"] = json!(pinged);
                }
                let mut text = format!(
                    "**Goes to**: {}\n**Pings**: {}\n**Posts**: {}\n**Colour**: {}",
                    clean(&line.channel),
                    if line.ping.is_empty() { "nobody".to_owned() } else { line.ping.iter().map(|p| clean(p)).collect::<Vec<_>>().join(", ") },
                    if line.post { "yes" } else { "no" },
                    clean(line.colour.as_deref().unwrap_or("its own"))
                );
                if line.ping.iter().any(|p| self.pings_everyone(p)) {
                    text.push_str(&format!("\n⚠ {}.", Self::NEVER_EVERYONE));
                }
                let colour = self.settings.colour(line.colour.as_deref().unwrap_or(""));
                json!({"embeds": [{"title": cut(kind, 240), "description": text, "color": colour}], "components": [
                    row(vec![channel]),
                    row(vec![ping]),
                    row(vec![button("Back", "huragok:s:messages", 2), button(if line.post { "Posts: yes" } else { "Posts: no" }, &cut(&format!("huragok:s:kind={kind}:post"), 100), 2)])
                ]})
            }
            told if told.starts_with("told") => {
                let at: usize = told.trim_start_matches("told").parse().unwrap_or(0);
                let from = (at * TOLD_A_PAGE).min(TOLD.len());
                let to = (from + TOLD_A_PAGE).min(TOLD.len());
                let mut lines = vec!["Who's pinged when each of these is posted: one pick sets every message of it. Pick nobody to ping nobody.".to_owned()];
                let mut rows = Vec::new();
                for (index, (about, kinds)) in TOLD.iter().enumerate().take(to).skip(from) {
                    let pinged: Vec<String> = kinds.iter().flat_map(|k| self.settings.kind(k).ping).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                    let shown: Vec<String> = pinged.iter().map(|p| self.pinged_role(p).map_or_else(|| clean(p), |r| format!("@{}", clean(&r.name)))).collect();
                    lines.push(format!("**{about}**: {}", if shown.is_empty() { "nobody".to_owned() } else { shown.join(", ") }));
                    if pinged.iter().any(|p| self.pings_everyone(p)) {
                        lines.push(format!("⚠ {}.", Self::NEVER_EVERYONE));
                    }
                    let mut select = json!({"type": 6, "custom_id": format!("huragok:s:{told}:ping:{index}"), "placeholder": cut(&format!("{about}: who's pinged"), 150), "min_values": 0, "max_values": 5});
                    let defaults: Vec<Value> = pinged.iter().filter_map(|p| self.pinged_role(p)).map(|r| json!({"id": r.id, "type": "role"})).collect();
                    if !defaults.is_empty() {
                        select["default_values"] = json!(defaults);
                    }
                    rows.push(row(vec![select]));
                }
                let pages = TOLD.len().div_ceil(TOLD_A_PAGE);
                let mut last = vec![back()];
                if at > 0 {
                    last.push(button("Before", &format!("huragok:s:told{}", at - 1), 2));
                }
                if at + 1 < pages {
                    last.push(button("More", &format!("huragok:s:told{}", at + 1), 2));
                }
                rows.push(row(last));
                json!({"embeds": [{"title": "Who gets told", "description": lines.join("\n"), "color": colour}], "components": rows})
            }
            "contact" => {
                let set = self.settings.text("contact.channel");
                let mut channel = json!({"type": 8, "custom_id": "huragok:s:contact:set:contact.channel", "placeholder": "Where the button lives", "channel_types": [0], "min_values": 0, "max_values": 1});
                if set.bytes().all(|b| b.is_ascii_digit()) && !set.is_empty() {
                    channel["default_values"] = json!([{"id": set, "type": "channel"}]);
                }
                let roles = self.settings.list("contact.thread_role");
                let mut role = json!({"type": 6, "custom_id": "huragok:s:contact:set:contact.thread_role", "placeholder": "The role brought into each thread", "min_values": 0, "max_values": 3});
                let defaults: Vec<Value> = roles.iter().filter(|r| r.bytes().all(|b| b.is_ascii_digit())).map(|r| json!({"id": r, "type": "role"})).collect();
                if !defaults.is_empty() {
                    role["default_values"] = json!(defaults);
                }
                let on = self.settings.on("contact.enabled");
                // Where the button is: "What contact button? Where?" (it was off, its channel unset, and nothing said so)
                let place = self.channel_id(&set);
                let posted = store::post(cx.db, "kept:contact").ok().flatten().and_then(|(message, channel, _)| Some((message?, channel?))).filter(|(m, c)| !m.is_empty() && *c == place);
                let guild = self.facts.guild.as_ref().map(|g| g.id.clone()).unwrap_or_default();
                let whereabouts = match posted {
                    _ if place.is_empty() => "The button is nowhere yet: pick the channel it lives in.".to_owned(),
                    Some((message, channel)) if on => format!("The button is here: https://discord.com/channels/{guild}/{channel}/{message}"),
                    _ if !on => format!("It's off: the button goes in <#{place}> once it's switched on."),
                    _ => format!("The button is on its way to <#{place}>."),
                };
                let text = format!("A button anyone can press to open a private thread with staff, and a ticket for it.\n\n{whereabouts}");
                json!({"embeds": [{"title": "Contact staff", "description": text, "color": colour}], "components": [
                    row(vec![channel]), row(vec![role]),
                    row(vec![back(), button(&format!("Contact staff: {}", if on { "on" } else { "off" }), "huragok:s:contact:toggle:contact.enabled", if on { 3 } else { 2 })])
                ]})
            }
            "appeals" => {
                let on = self.settings.on("appeals.enabled");
                let allowed = self.settings.list("appeals.for");
                let options: Vec<Value> = [("ban", "Can appeal: bans"), ("kick", "Can appeal: kicks"), ("mute", "Can appeal: mutes")]
                    .iter()
                    .map(|(value, label)| json!({"label": label, "value": value, "default": allowed.iter().any(|a| a == value)}))
                    .collect();
                let what = json!({"type": 3, "custom_id": "huragok:s:appeals:set:appeals.for", "placeholder": "What can be appealed", "options": options, "min_values": 1, "max_values": 3});
                let questions = self.settings.list("appeals.questions");
                let text = format!(
                    "Someone asks the staff to lift what's against them (`/appeal`), and hears how it went.\n\n**What can be appealed**: {}\n**The questions**: {}",
                    if allowed.is_empty() { "bans".to_owned() } else { allowed.iter().map(|a| clean(a)).collect::<Vec<_>>().join(", ") },
                    questions.iter().map(|q| format!("“{}”", clean(q))).collect::<Vec<_>>().join(", ")
                );
                json!({"embeds": [{"title": "Appeals", "description": text, "color": colour}], "components": [
                    row(vec![what]),
                    row(vec![back(), button(&format!("Appeals: {}", if on { "on" } else { "off" }), "huragok:s:appeals:toggle:appeals.enabled", if on { 3 } else { 2 }), button("The questions", "huragok:s:appeals:lines:appeals.questions", 2)])
                ]})
            }
            _ => {
                let steps = self.steps(cx);
                let text = format!("{}\n\nEach change takes effect straight away, in the same settings Huragok's window edits.", steps.join("\n"));
                json!({"embeds": [{"title": "Huragok's bot", "description": text, "color": colour}], "components": [
                    row(vec![button("Channels", "huragok:s:channels", 1), button("Ranks", "huragok:s:ranks", 1), button("What it does", "huragok:s:features", 1), button("Server feeds", "huragok:s:feeds", 1), button("Tickets", "huragok:s:tickets", 2)]),
                    row(vec![button("Messages", "huragok:s:messages", 2), button("Who gets told", "huragok:s:told", 2), button("Contact staff", "huragok:s:contact", 2), button("Appeals", "huragok:s:appeals", 2), button("Check", "huragok:s:check", 2)]),
                    row(vec![button("Commands", "huragok:s:commands", 2), button("Event rules", "huragok:s:rules", 2)])
                ]})
            }
        }
    }

    /// One command's page: what it does, who may use it now and its own, and a pick of what this member may set it to
    /// (D47: nothing above their own rank, nothing at all on a command set above it; `off` only the host's). `said`: how
    /// the last change went, on top.
    fn command_panel(&self, cx: &Cx<'_>, key: &str, rank: Rank, said: &str) -> Value {
        let colour = 0x5865F2;
        let back = row(vec![button("Back", "huragok:s:home", 2), button("Commands", "huragok:s:commands", 2)]);
        let Some((_, shown, help, default)) = command_entries().into_iter().find(|(k, ..)| k == key) else {
            return json!({"embeds": [{"title": "Commands", "description": "That command isn't one any more.", "color": colour}], "components": [back]});
        };
        let set = vergil::Book::new(cx.db).command_ranks().unwrap_or_default();
        let own = vergil::rank::Needs::Rank(default);
        let now = set.get(key).copied().unwrap_or(own);
        let mut options: Vec<Value> = Vec::new();
        for word in ["everyone", "member", "probationary", "moderator", "admin", "faculty", "host", "off", "default"] {
            let to = if word == "default" { own } else { vergil::rank::Needs::parse(word).unwrap_or(own) };
            if to == now || vergil::rank::may_change(rank, key, now, to).is_some() {
                continue;
            }
            let label = match word {
                "default" => format!("Back to its own: {}", own.word()),
                "off" => "Off: nobody, faculty included".to_owned(),
                other => format!("{} and up", vergil::Rank::parse(other).map_or_else(|| other.to_owned(), |r| if r == Rank::Player { "everyone".to_owned() } else { r.plural() })),
            };
            options.push(json!({"label": cut(&label, 100), "value": word}));
        }
        let mut lines = Vec::new();
        if !said.is_empty() {
            lines.push(said.to_owned());
        }
        lines.push(format!("**{}**: {}", clean(&shown), clean(&help)));
        lines.push(format!("**Who may use it now**: {}{}", needs_said(now), if now != own { " (changed)" } else { "" }));
        lines.push(format!("**Its own**: {}", own.word()));
        let mut rows = Vec::new();
        if options.is_empty() {
            let why = vergil::rank::may_change(rank, key, now, vergil::rank::Needs::Rank(Rank::Player)).unwrap_or_else(|| "Nothing else you may set it to.".to_owned());
            lines.push(why);
        } else {
            rows.push(row(vec![json!({"type": 3, "custom_id": cut(&format!("huragok:s:cmd={key}:rank"), 100), "placeholder": "Who may use it: pick", "options": options, "min_values": 1, "max_values": 1})]));
        }
        rows.push(back);
        json!({"embeds": [{"title": cut(&format!("Commands: {shown}"), 240), "description": lines.join("\n"), "color": colour}], "components": rows})
    }

    /// A command's rank changed from its page, as Vergil changes one from the window: D47 checked, the row written
    /// (none for its own default), logged and on the audit feed. How it went.
    fn command_rank_from_discord(&mut self, cx: &Cx<'_>, key: &str, rank: Rank, wanted: &str, who: &crate::clean::Shown) -> String {
        let Some((.., default)) = command_entries().into_iter().find(|(k, ..)| k == key) else { return "That command isn't one any more.".to_owned() };
        let book = vergil::Book::new(cx.db);
        let set = book.command_ranks().unwrap_or_default();
        let change = match vergil::RankChange::plan(&set, rank, key, default, wanted, "!") {
            Ok(change) => change,
            Err(why) => return why,
        };
        if change.same() {
            if change.stored.is_none() && change.had_row {
                let _ = book.set_command_rank(key, None);
            }
            return change.said();
        }
        if book.set_command_rank(key, change.stored).is_err() {
            return "Not changed: the database couldn't be written.".to_owned();
        }
        let what = format!("who may use {}: {} -> {}", change.shown, needs_said(change.before), needs_said(change.after));
        self.log(crate::bot::Level::Info, format!("{} ({}) set {what}, from Discord", who.as_str(), rank.word()));
        let line = crate::texts::say(&self.settings, "audit.setup", &[("who", who.as_str()), ("what", &clean(&what))]);
        self.audit(cx, "audit-setup", &line);
        change.said()
    }

    /// Whether a channel picked works for what it's for, said at once on the panel: the bot can see it and post there,
    /// and a staff channel isn't one everyone reads (a channel for everyone, `status` or `info`, may be).
    pub(crate) fn verdict(&self, key: &str, set: &str) -> String {
        if set.trim().is_empty() {
            return String::new();
        }
        let Some(channel) = self.facts.find_channel(set) else {
            return " ⚠ The bot can't see it: is it in this Discord, and may the bot's role view it?".to_owned();
        };
        let staff = crate::settings::shape_of(key) != crate::settings::Shape::Post;
        if staff && self.facts.everyone_reads(channel) && !self.settings.on("feeds.public") {
            return " ⚠ @everyone can read it, so staff cards won't go there: make it private".to_owned();
        }
        if !self.facts.has(crate::facts::bits::VIEW | crate::facts::bits::SEND | crate::facts::bits::EMBED, Some(channel)) {
            return " ⚠ The bot can't post there: give its role View Channel, Send Messages and Embed Links in it".to_owned();
        }
        " ✅ The bot can post there".to_owned()
    }

    /// What's left to do, worked out fresh: each done or not.
    fn steps(&self, cx: &Cx<'_>) -> Vec<String> {
        let mark = |done: bool| if done { "✅" } else { "⬜" };
        let on = FEATURES.iter().filter(|(k, _, _)| *k != "personas.enabled" && self.settings.on(k)).count();
        let channels = !self.settings.text("channels.staff").is_empty() && !self.settings.text("channels.logs").is_empty();
        let ranks = crate::ranks::KEYS.iter().any(|(_, k)| !self.settings.list(&format!("ranks.{k}")).is_empty());
        let feeds = !crate::serverfeed::feeds(cx.db).is_empty();
        let told = TOLD[0].1.iter().all(|kind| !self.settings.kind(kind).ping.is_empty());
        vec![
            format!("{} **What it does**: {on} switched on", mark(on > 0)),
            format!("{} **Channels**: staff and logs are all a small Discord needs", mark(channels)),
            format!("{} **Ranks**: which of your roles are moderators and admins", mark(ranks)),
            format!("{} **Server feeds**: a channel showing each server, for watching", mark(feeds)),
            format!("{} **Who gets told**: who's pinged when a server's in trouble, a player calls, a report comes in", mark(told)),
        ]
    }

    /// A press on a panel: faculty alone, asked every time.
    pub(crate) fn panel_press(&mut self, cx: &Cx<'_>, i: &Interaction, parts: &[&str]) {
        if self.rank_of(cx, i) < Rank::Faculty {
            self.answer(cx, i, "Setting the bot up is for faculty.", None);
            return;
        }
        // The Event rules pages (E9 stage 6, P20): their own module
        if parts.first().is_some_and(|p| *p == "rules" || *p == "marks" || p.starts_with("rule=") || p.starts_with("rt=")) {
            self.rules_press(cx, i, parts);
            return;
        }
        let who = self.who(cx, i);
        let page = parts.first().copied().unwrap_or("home");
        match parts {
            ["check"] => {
                let text = self.check(cx);
                self.look_answer(cx, i, &text);
                return;
            }
            [page, "set", key] => {
                let values = i.values();
                let value = if key.starts_with("ranks.") || key.ends_with("thread_role") || *key == "appeals.for" { json!(values) } else { json!(values.first().cloned().unwrap_or_default()) };
                if *key == "ranks.faculty" && values.is_empty() {
                    self.answer(cx, i, "There has to be someone faculty.", None);
                    return;
                }
                if *key == "ranks.faculty" {
                    let now = self.settings.list("ranks.faculty");
                    let new: Vec<String> = values.iter().filter(|v| !now.contains(v)).cloned().collect();
                    if !new.is_empty() {
                        // Giving faculty asks first, saying why (D24)
                        let named = new.iter().map(|f| format!("<@{f}>")).collect::<Vec<_>>().join(", ");
                        let text = format!(
                            "Make {named} faculty? Faculty is the most powerful rank anyone but the host can give: they set this bot up, \
                             choose who else is faculty, and once their account is linked they're faculty in game too, every command on \
                             everyone but the host. Nothing changes until you say yes."
                        );
                        self.faculty_asked.insert(i.who().id(), values.clone());
                        let buttons = row(vec![button("Yes, make them faculty", "huragok:s:faculty:sure", 4), button("No", "huragok:s:faculty", 2)]);
                        self.update(cx, i, json!({"embeds": [{"title": "Faculty", "description": text, "color": 0xE67E22}], "components": [buttons]}));
                        return;
                    }
                }
                self.change(cx, key, value, &who);
                let body = self.panel(cx, page);
                self.update(cx, i, body);
                return;
            }
            ["faculty", "sure"] => {
                let Some(values) = self.faculty_asked.remove(&i.who().id()) else {
                    self.answer(cx, i, "That question has gone (Huragok started again since): pick them again.", None);
                    return;
                };
                self.change(cx, "ranks.faculty", json!(values), &who);
                let body = self.panel(cx, "faculty");
                self.update(cx, i, body);
                return;
            }
            [page, "toggle", key] => {
                let now = self.settings.get(key).as_bool().unwrap_or(false);
                self.change(cx, key, json!(!now), &who);
                let body = self.panel(cx, page);
                self.update(cx, i, body);
                return;
            }
            ["features", "recommended"] => {
                for key in RECOMMENDED {
                    self.change(cx, key, json!(true), &who);
                }
            }
            ["feeds", "feed", server] => {
                let server: i64 = server.parse().unwrap_or(0);
                let channel = i.values().first().cloned().unwrap_or_default();
                let _ = crate::serverfeed::set_feed(cx.db, server, &channel, &["all"]);
                let name = self.server_name(cx, server);
                let line = crate::texts::say(&self.settings, "audit.setup", &[("who", who.as_str()), ("what", &format!("{}'s feed channel: {}", clean(&name), if channel.is_empty() { "none".to_owned() } else { format!("<#{channel}>") }))]);
                self.audit(cx, "audit-setup", &line);
            }
            ["commands", "pick", _] => {
                let key = i.values().first().cloned().unwrap_or_default();
                let body = self.command_panel(cx, &key, self.rank_of(cx, i), "");
                self.update(cx, i, body);
                return;
            }
            [command, "rank"] if command.starts_with("cmd=") => {
                let key = &command[4..];
                let wanted = i.values().first().cloned().unwrap_or_default();
                let rank = self.rank_of(cx, i);
                let said = self.command_rank_from_discord(cx, key, rank, &wanted, &who);
                let body = self.command_panel(cx, key, rank, &clean(&said));
                self.update(cx, i, body);
                return;
            }
            ["messages", "pick", _] => {
                let kind = i.values().first().cloned().unwrap_or_default();
                let body = self.panel(cx, &format!("kind={kind}"));
                self.update(cx, i, body);
                return;
            }
            [page, "ping", index] if page.starts_with("told") => {
                let Some((about, kinds)) = index.parse::<usize>().ok().and_then(|n| TOLD.get(n)) else {
                    self.answer(cx, i, "That isn't one of the groups any more: open Who gets told again.", None);
                    return;
                };
                let roles = i.values();
                let ping = serde_json::to_string(&roles).unwrap_or_default();
                for kind in *kinds {
                    let _ = cx.db.execute("INSERT INTO discord_kinds (kind, ping) VALUES (?1, ?2) ON CONFLICT (kind) DO UPDATE SET ping = excluded.ping", db::rusqlite::params![kind, ping]);
                }
                let whom = if roles.is_empty() { "nobody".to_owned() } else { roles.iter().map(|r| format!("<@&{r}>")).collect::<Vec<_>>().join(", ") };
                let line = crate::texts::say(&self.settings, "audit.setup", &[("who", who.as_str()), ("what", &format!("who's told of {}: {whom}", about.to_lowercase()))]);
                self.reload(cx, false);
                self.audit(cx, "audit-setup", &line);
                let body = self.panel(cx, page);
                self.update(cx, i, body);
                return;
            }
            [kind, field] if kind.starts_with("kind=") => {
                let kind = &kind[5..];
                let (column, value): (&str, Value) = match *field {
                    "channel" => ("channel", json!(i.values().first().cloned().unwrap_or_else(|| self.settings.kind(kind).channel))),
                    "ping" => ("ping", json!(serde_json::to_string(&i.values()).unwrap_or_default())),
                    _ => ("post", json!(i64::from(!self.settings.kind(kind).post))),
                };
                self.change_kind(cx, kind, column, &value, &who);
                let body = self.panel(cx, &format!("kind={kind}"));
                self.update(cx, i, body);
                return;
            }
            [_, "ask", key] => {
                let now = self.settings.get(key).to_string();
                self.form(cx, i, &format!("huragok:s:{page}:answer:{key}"), "A number", vec![crate::moderation::text_box("value", key, "", true, false, &now)]);
                return;
            }
            ["faculty"] => {
                self.faculty_asked.remove(&i.who().id()); // a No, or the page opened again
            }
            [_, "lines", key] => {
                let now = self.settings.list(key).join("\n");
                self.form(cx, i, &format!("huragok:s:{page}:lines:{key}"), "One to a line", vec![crate::moderation::text_box("value", key, "", true, true, &now)]);
                return;
            }
            _ => {}
        }
        let body = self.panel(cx, page);
        self.update(cx, i, body);
    }

    /// A panel's form (a number) sent.
    pub(crate) fn panel_form(&mut self, cx: &Cx<'_>, i: &Interaction, parts: &[&str]) {
        if self.rank_of(cx, i) < Rank::Faculty {
            self.answer(cx, i, "Setting the bot up is for faculty.", None);
            return;
        }
        if parts.first().is_some_and(|p| *p == "rules" || p.starts_with("rule=") || p.starts_with("rt=")) {
            self.rules_form(cx, i, parts);
            return;
        }
        let who = self.who(cx, i);
        if let [page, "lines", key] = parts {
            // One to a line, as many as a form can ask (five)
            let lines: Vec<String> = i.field("value").lines().map(str::trim).filter(|l| !l.is_empty()).take(5).map(str::to_owned).collect();
            if lines.is_empty() {
                self.answer(cx, i, "There has to be one at least.", None);
                return;
            }
            self.change(cx, key, json!(lines), &who);
            let body = self.panel(cx, page);
            self.update(cx, i, body);
            return;
        }
        if let [page, "answer", key] = parts {
            let typed = i.field("value");
            match typed.trim().parse::<f64>() {
                Ok(number) if number.is_finite() && number >= 0.0 => {
                    self.change(cx, key, json!(number), &who);
                    let body = self.panel(cx, page);
                    self.update(cx, i, body);
                }
                _ => self.answer(cx, i, "That has to be a number.", None),
            }
        }
    }

    /// One setting changed, as the GUI changes it: written, said in the audit feed, in force at once.
    fn change(&mut self, cx: &Cx<'_>, key: &str, value: Value, who: &crate::clean::Shown) {
        let _ = store::set_setting(cx.db, key, &value, cx.clock.wall);
        let shown = match &value {
            Value::Bool(true) => "on".to_owned(),
            Value::Bool(false) => "off".to_owned(),
            Value::String(s) if s.bytes().all(|b| b.is_ascii_digit()) && !s.is_empty() => format!("<#{s}>"),
            other => clean(&other.to_string()),
        };
        let line = crate::texts::say(&self.settings, "audit.setup", &[("who", who.as_str()), ("what", &format!("{key}: {shown}"))]);
        self.reload(cx, false);
        self.audit(cx, "audit-setup", &line);
    }

    fn change_kind(&mut self, cx: &Cx<'_>, kind: &str, column: &str, value: &Value, who: &crate::clean::Shown) {
        let text = match value {
            Value::String(s) => Some(s.clone()),
            _ => None,
        };
        let number = value.as_i64();
        let sql = format!("INSERT INTO discord_kinds (kind, {column}) VALUES (?1, ?2) ON CONFLICT (kind) DO UPDATE SET {column} = excluded.{column}");
        let _ = match (text, number) {
            (Some(t), _) => cx.db.execute(&sql, db::rusqlite::params![kind, t]),
            (None, Some(n)) => cx.db.execute(&sql, db::rusqlite::params![kind, n]),
            _ => Ok(0),
        };
        let line = crate::texts::say(&self.settings, "audit.setup", &[("who", who.as_str()), ("what", &format!("{kind}: its {column} changed"))]);
        self.reload(cx, false);
        self.audit(cx, "audit-setup", &line);
    }
}
