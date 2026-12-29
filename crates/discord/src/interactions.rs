//! Interactions: a slash command, a press, a pick, a form, a name being typed (the Python version's `client.py`,
//! `slash.py` and the routing of `buttons.py`). Every answer goes through the outbox at the top of its priorities (D5),
//! within the 3 seconds Discord gives: what's asked is answered from the database, on this thread, at once.
//!
//! - **Every in-game command is a slash command**, its boxes made from its usage line, run through Vergil as the
//!   member who typed it at the rank their roles give them ([`vergil::Vergil::discord`]): the same guards, the same
//!   ledger. Staff's only show to members with `commands.staff_permission`: rank is what decides, whatever shows
//!   (discord-command-visibility).
//! - **Answers are private** unless `commands.public` lists the command, and go after `answers.*_minutes` (14 at
//!   most: Discord's limit on touching an interaction's answer).
//! - **Whole player IDs are cut below admin**, and in every public answer; **choices offered as someone types carry
//!   a salted stand-in, never a player ID** (anyone can read what an autocomplete sends).
//! - **The commands are registered only when they change** (their digest kept in `discord_posts`), at most 4 times
//!   in 120 seconds (measured on Discord), and read back after a sign-in, as removing the bot deletes them unsaid.

use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use vergil::Rank;

use crate::bot::{Asked, Bot, Cx, Level, Then};
use crate::clean::{clean, clean_for, cut};
use crate::model::Interaction;
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::store;
use crate::texts::say;

/// Discord's interaction answers.
pub mod answer {
    /// A message.
    pub const MESSAGE: u8 = 4;
    /// "Thinking…", then the answer.
    pub const DEFERRED: u8 = 5;
    /// The message pressed on, changed.
    pub const UPDATE: u8 = 7;
    /// Choices as someone types.
    pub const CHOICES: u8 = 8;
    /// A form.
    pub const FORM: u8 = 9;
}
/// Only the asker sees it.
pub const EPHEMERAL: u64 = 64;
/// Registrations at once, and the window they're counted in (measured on Discord, 31 October 2026).
pub const REGISTRATIONS: usize = 4;
/// The window.
pub const REGISTRATION_WINDOW: Duration = Duration::from_secs(120);
/// Discord lets the bot touch an interaction's answer for 15 minutes: kept under.
pub const MOST_LASTS: Duration = Duration::from_secs(14 * 60);
/// What one answer shows at most.
pub const MOST_SHOWN: usize = 1900;
/// Choices kept for what was offered as someone typed (X5).
const MOST_CHOICES_KEPT: usize = 2000;

/// What only makes sense typed in a game, or has a better form here.
const NOT_FROM_DISCORD: [&str; 4] = ["help", "strikes", "respawn", "say"];
/// What's answered later than Discord's 3 seconds: every server asked first (`!checkip`, P13).
const ANSWERED_LATER: [&str; 1] = ["checkip"];
/// Names Discord has for the bot's own.
const OWN: [&str; 12] = ["huragok", "note", "flag", "ticket", "report", "appeal", "status", "case", "tickets", "link", "unlink", "mods"];
/// Where the game's name would mislead here.
const NAMED_FOR_DISCORD: [(&str, &str); 4] = [("rules", "bannedwords"), ("bannames", "bannednames"), ("pardon", "letback"), ("pardonplayer", "clearstrikes")];
/// What changes one server: which one is never guessed, or done to all of them.
const ON_ONE_SERVER: [&str; 12] =
    ["say", "passvote", "cancelvote", "restartserver", "toggleglobal", "toggleteam", "toggleproxy", "togglevoice", "shuffle", "balance", "savegame", "cancelrestart"];

/// What a list offers as someone types, for the commands where that isn't everyone: only who it could do anything for.
const ONLY_IF: [(&str, &[&str]); 6] = [("unban", &["banned"]), ("pardon", &["kicked"]), ("unmute", &["muted"]), ("allowvote", &["novoted"]), ("pardonplayer", &["struck"]), ("demote", &["ranked"])];
/// And never who it already stands for (a mute isn't here: mutes stack, so a muted player can be given more, decided
/// 3 December 2026).
const UNLESS: [(&str, &[&str]); 2] = [("ban", &["banned"]), ("novote", &["novoted"])];

/// How a player stands now, for a list of who to act on.
struct Stands {
    banned: bool,
    kicked: bool,
    muted: bool,
    novoted: bool,
    struck: bool,
    rank: Option<String>,
}

impl Stands {
    fn has(&self, what: &str) -> bool {
        match what {
            "banned" => self.banned,
            "kicked" => self.kicked,
            "muted" => self.muted,
            "novoted" => self.novoted,
            "struck" => self.struck,
            "ranked" => self.rank.is_some(),
            _ => false,
        }
    }

    /// Their tag, then how they stand: "Bravo 1a2b3c4d (#4) [Alpha] · muted".
    fn said(&self, tag: &str) -> String {
        let mut words = vec![tag.to_owned()];
        for (on, word) in [(self.banned, "banned"), (self.kicked, "kicked"), (self.muted, "muted"), (self.novoted, "no votes"), (self.struck, "has strikes")] {
            if on {
                words.push(word.to_owned());
            }
        }
        if let Some(rank) = &self.rank {
            words.push(Rank::parse(rank).map_or_else(|| rank.clone(), |r| r.said().to_owned()));
        }
        words.join(" · ")
    }
}

/// Vergil names a command as it's typed in game (`!kick is for moderators and up.`): here, it's the slash command
/// they typed.
fn as_named_here(text: &str, word: &str, here: &str) -> String {
    let mut chars = text.chars();
    if let Some(first) = chars.next()
        && !first.is_alphanumeric()
        && first != '/'
        && let Some(after) = chars.as_str().strip_prefix(word)
        && !after.starts_with(|c: char| c.is_alphanumeric())
    {
        return format!("/{here}{after}");
    }
    text.to_owned()
}

/// One box of a game command.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Box_ {
    name: &'static str,
    description: &'static str,
    required: bool,
    player: bool,
}

/// A game command's boxes, from its usage line: `<player> [time] [reason]` is player, time and reason, so what's
/// written in one can't be read as another (a reason starting "never" or "2h" is only a reason).
fn boxes(usage: &str) -> Vec<Box_> {
    let mut out: Vec<Box_> = Vec::new();
    let mut rest = usage;
    while let Some(start) = rest.find(['<', '[']) {
        let open = rest.as_bytes()[start] as char;
        let close = if open == '<' { '>' } else { ']' };
        let Some(end) = rest[start..].find(close) else { break };
        let inner = rest[start + 1..start + end].to_lowercase();
        let required = open == '<';
        rest = &rest[start + end + 1..];
        let first = out.is_empty();
        let head = inner.split('|').next().unwrap_or("").trim().to_owned();
        let b = if first && (head.contains("player") || head.starts_with('@')) {
            Box_ { name: "player", description: "Who: pick from the list as you type", required, player: true }
        } else if head == "list" && out.first().is_some_and(|b| b.player) {
            // A strike's list, or the strikes to clear: offered as they're typed
            Box_ { name: "rule", description: "Which list: pick as you type", required, player: false }
        } else if head.starts_with("time") {
            Box_ { name: "time", description: "How long: 30m, 2h, 7d (perm: for good)", required, player: false }
        } else if matches!(head.as_str(), "why" | "reason" | "note") {
            Box_ { name: "reason", description: "Why", required, player: false }
        } else if head == "number" {
            Box_ { name: "number", description: "Its number", required, player: false }
        } else if head == "lines" {
            Box_ { name: "lines", description: "How many lines", required, player: false }
        } else if head == "red" {
            // `!team`'s: offered as a pick of the eight (vergil::command::TEAMS)
            Box_ { name: "team", description: "Which team", required, player: false }
        } else if head == "ip" {
            // `!checkip`'s address (P13): said back to nobody but whoever asks
            Box_ { name: "address", description: "The address (only you read the answer)", required, player: false }
        } else {
            Box_ { name: "words", description: "What follows, as in game", required: false, player: false }
        };
        if !out.iter().any(|o| o.name == b.name) {
            out.push(b);
        }
    }
    // Required boxes first, as Discord asks
    out.sort_by_key(|b| !b.required);
    out
}

/// Whether a word is one a command's usage offers where its time goes, beside a time: `gameover` and `off` in
/// `[time | gameover | off]`.
fn offered_for_time(usage: &str, value: &str) -> bool {
    let value = value.trim();
    usage
        .split(['<', '['])
        .filter_map(|part| part.split(['>', ']']).next())
        .filter(|inner| inner.trim_start().to_lowercase().starts_with("time"))
        .flat_map(|inner| inner.split('|'))
        .map(str::trim)
        .any(|word| !word.eq_ignore_ascii_case("time") && word.eq_ignore_ascii_case(value))
}

/// A game command's boxes here: its usage line's, and for a mute the pick a form has that the game never takes as
/// words (decided 3 December 2026): what it silences (`silence`). A shadow mute is `/shadowmute` alone, as in game:
/// one way per action (decided 4 December 2026, which dropped `/mute`'s shadow pick).
fn boxes_of(name: &str, usage: &str) -> Vec<Box_> {
    let mut out = boxes(usage);
    if matches!(name, "mute" | "shadowmute") {
        let at = out.iter().position(|b| b.player).map_or(0, |p| p + 1);
        out.insert(at, Box_ { name: "silence", description: "Only their voice, or only their text (empty: both)", required: false, player: false });
    }
    out
}

/// A name as Discord takes one: lower case, 1 to 32 of letters, digits, `-` and `_`.
/// Text in pages of at most `most` characters: broken between lines, and a line longer than a page between words (a
/// word longer than a page, which no list has, cut where it must be).
pub(crate) fn pages(text: &str, most: usize) -> Vec<String> {
    let most = most.max(1);
    // Each piece fits a page; whether it starts a line of its own
    let mut pieces: Vec<(String, bool)> = Vec::new();
    for line in text.lines() {
        if line.chars().count() <= most {
            pieces.push((line.to_owned(), true));
            continue;
        }
        let mut chunk = String::new();
        let mut first = true;
        for word in line.split(' ') {
            let word: String = word.chars().take(most).collect();
            if !chunk.is_empty() && chunk.chars().count() + 1 + word.chars().count() > most {
                pieces.push((std::mem::take(&mut chunk), first));
                first = false;
            }
            if !chunk.is_empty() {
                chunk.push(' ');
            }
            chunk.push_str(&word);
        }
        if !chunk.is_empty() {
            pieces.push((chunk, first));
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut page = String::new();
    for (piece, new_line) in pieces {
        let joint = if new_line { "\n" } else { " " };
        if !page.is_empty() && page.chars().count() + joint.len() + piece.chars().count() > most {
            out.push(std::mem::take(&mut page));
        }
        if !page.is_empty() {
            page.push_str(joint);
        }
        page.push_str(&piece);
    }
    if !page.is_empty() || out.is_empty() {
        out.push(page);
    }
    out
}

fn slash_name(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(32).collect()
}

impl Bot {
    // ---- answering -----------------------------------------------------------------------------------------------

    fn callback(&mut self, cx: &Cx<'_>, i: &Interaction, kind: u8, data: Value, lasts: Option<Duration>) {
        let call = Call::new(Method::Post, format!("interactions/{}/{}/callback", i.id, i.token), Some(json!({"type": kind, "data": data}))).without_token();
        let then = Then::Answered { token: i.token.clone(), lasts: lasts.map(|l| l.min(MOST_LASTS)) };
        self.put(cx, Queued::new(call, Priority::Answer, format!("interaction:{}", i.id), "an answer to someone in Discord", then));
    }

    /// A private answer, cut for whoever reads it and cleaned: it goes after `lasts`.
    pub(crate) fn answer(&mut self, cx: &Cx<'_>, i: &Interaction, text: &str, lasts: Option<Duration>) {
        let body = json!({"content": cut(text, MOST_SHOWN), "flags": EPHEMERAL, "allowed_mentions": {"parse": []}});
        self.callback(cx, i, answer::MESSAGE, body, lasts);
    }

    /// A private answer of something done: it goes after `answers.done_minutes`.
    pub(crate) fn done_answer(&mut self, cx: &Cx<'_>, i: &Interaction, text: &str) {
        let lasts = self.lasts("done_minutes");
        self.answer(cx, i, text, lasts);
    }

    /// A private answer someone asked to read: it goes after `answers.looks_minutes`.
    pub(crate) fn look_answer(&mut self, cx: &Cx<'_>, i: &Interaction, text: &str) {
        let lasts = self.lasts("looks_minutes");
        self.answer(cx, i, text, lasts);
    }

    /// A message of embeds and components, private.
    pub(crate) fn answer_with(&mut self, cx: &Cx<'_>, i: &Interaction, mut body: Value, lasts: Option<Duration>) {
        body["flags"] = json!(EPHEMERAL);
        body["allowed_mentions"] = json!({"parse": []});
        self.callback(cx, i, answer::MESSAGE, body, lasts);
    }

    /// The message pressed on, changed in place (a setup panel).
    pub(crate) fn update(&mut self, cx: &Cx<'_>, i: &Interaction, body: Value) {
        self.callback(cx, i, answer::UPDATE, body, None);
    }

    /// A form.
    pub(crate) fn form(&mut self, cx: &Cx<'_>, i: &Interaction, custom_id: &str, title: &str, components: Vec<Value>) {
        let body = json!({"custom_id": custom_id, "title": cut(title, 45), "components": components});
        self.callback(cx, i, answer::FORM, body, None);
    }

    /// How long an answer of this kind stays (`answers.<key>`).
    pub(crate) fn lasts_of(&self, key: &str) -> Option<Duration> {
        self.lasts(key)
    }

    /// A message of embeds for the channel to read (not private).
    pub(crate) fn public_with(&mut self, cx: &Cx<'_>, i: &Interaction, mut body: Value, lasts: Option<Duration>) {
        body["allowed_mentions"] = json!({"parse": []});
        self.callback(cx, i, answer::MESSAGE, body, lasts);
    }

    fn lasts(&self, key: &str) -> Option<Duration> {
        let minutes = self.settings.number(&format!("answers.{key}"));
        (minutes > 0.0).then(|| Duration::from_secs_f64(minutes * 60.0).min(MOST_LASTS))
    }

    // ---- who's asking ---------------------------------------------------------------------------------------

    /// Their rank, from their roles here.
    pub(crate) fn rank_of(&self, cx: &Cx<'_>, i: &Interaction) -> Rank {
        let who = i.who();
        let found = crate::ranks::rank_of(&self.settings, &self.facts, &who, cx.clock.wall);
        // The host, known by their link (D24); never given here
        let linked = crate::links::player_of(cx.db, &who.id()).map_or(Rank::Player, |(player, _)| vergil::Book::new(cx.db).rank_by_id(&player).unwrap_or(Rank::Player));
        crate::ranks::with_link(found, linked)
    }

    /// Them, as Vergil runs a command for them: named as `commands.shown_as` says, at their rank as it runs in game.
    pub(crate) fn as_member(&self, cx: &Cx<'_>, i: &Interaction, server: Option<i64>) -> vergil::Member {
        let who = i.who();
        let rank = crate::ranks::in_game(&self.settings, self.rank_of(cx, i));
        let name = crate::clean::member_name(&who.shown());
        let shown = self.settings.text("commands.shown_as");
        let shown = if shown.is_empty() { name } else { crate::texts::fill(&shown, &[("name", &name)]) };
        let player = crate::links::player_of(cx.db, &who.id()).map(|(p, _)| p);
        vergil::Member { member: who.id(), name: shown, rank, player, server }
    }

    /// Them, the one way, for a card or a line: their name here, with the player their account's linked to.
    pub(crate) fn who(&self, cx: &Cx<'_>, i: &Interaction) -> crate::clean::Shown {
        let who = i.who();
        self.actor(cx, &who.shown(), Some(&who.id()))
    }

    /// A stand-in for a player's ID in a choice: theirs for as long as Huragok's up, never their ID itself.
    pub(crate) fn opaque(&mut self, player: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.choice_salt().as_bytes());
        hasher.update(player.to_lowercase().as_bytes());
        let value = format!("p:{}", hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect::<String>());
        self.chosen.retain(|(v, _)| *v != value);
        self.chosen.push_back((value.clone(), player.to_lowercase()));
        while self.chosen.len() > MOST_CHOICES_KEPT {
            self.chosen.pop_front();
        }
        value
    }

    /// What was picked or typed, as the commands take it: the player behind a choice, or the words as they are.
    pub(crate) fn meant(&self, value: &str) -> String {
        let value = value.trim();
        self.chosen.iter().find(|(v, _)| v == value).map_or_else(|| value.to_owned(), |(_, p)| p.clone())
    }

    fn choice_salt(&mut self) -> String {
        if self.salt.is_empty() {
            let mut hasher = Sha256::new();
            hasher.update(format!("{:?}{}", std::time::Instant::now(), std::process::id()).as_bytes());
            self.salt = hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
        }
        self.salt.clone()
    }

    // ---- the router ----------------------------------------------------------------------------------------

    /// One interaction.
    pub(crate) fn interaction(&mut self, cx: &Cx<'_>, i: Interaction) {
        if self.settings.mode() != "bot" {
            return;
        }
        let guild = self.settings.guild();
        if let Some(from) = &i.guild_id
            && !guild.is_empty()
            && from != &guild
            && !(i.kind == 2 && i.name() == "huragok")
        {
            self.answer(cx, &i, "This bot works in another Discord.", None);
            return;
        }
        match i.kind {
            2 => self.command(cx, &i),
            3 => self.component(cx, &i),
            4 => self.autocomplete(cx, &i),
            5 => self.submitted(cx, &i),
            _ => {}
        }
    }

    fn command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let name = i.name();
        match name.as_str() {
            "huragok" => self.huragok_command(cx, i),
            "case" => self.case_command(cx, i),
            "ticket" => self.ticket_command(cx, i),
            "tickets" => self.tickets_command(cx, i),
            "report" | "Report message" => self.report_command(cx, i),
            "appeal" => self.appeal_command(cx, i),
            "link" => self.link_command(cx, i),
            "unlink" => self.unlink_command(cx, i),
            "note" | "flag" => self.note_command(cx, i),
            "status" => self.status_command(cx, i),
            "stats" => self.stats_command(cx, i),
            "notify" => self.notify_command(cx, i),
            "server" => self.power_command(cx, i),
            "side" | "togglesides" => self.side_command(cx, i),
            "leaderboard" => self.leaderboard_command(cx, i),
            "mods" => {
                let text = self.mods_on(cx);
                self.look_answer(cx, i, &text);
            }
            other => self.game_command_from_discord(cx, i, other),
        }
    }

    fn component(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let id = i.name();
        let parts: Vec<&str> = id.split(':').collect();
        match parts.as_slice() {
            ["huragok", "t", number, action] => {
                let number: i64 = number.parse().unwrap_or(0);
                self.ticket_button(cx, i, number, action);
            }
            ["huragok", "s", ..] => self.panel_press(cx, i, &parts[2..]),
            ["huragok", "contact", "open"] => self.contact_pressed(cx, i),
            ["huragok", "contact", "close", number] => self.contact_close_pressed(cx, i, number.parse().unwrap_or(0)),
            ["huragok", "power", rest @ ..] => self.power_pressed(cx, i, rest),
            ["huragok", "link", "yes", code] => self.link_confirmed(cx, i, code),
            ["huragok", "link", "no"] => {
                let text = say(&self.settings, "link.not_linked_then", &[]);
                self.update(cx, i, json!({"content": text, "components": []}));
            }
            _ => self.answer(cx, i, "That's from before: it does nothing now.", None),
        }
    }

    fn submitted(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let id = i.name();
        let parts: Vec<&str> = id.split(':').collect();
        match parts.as_slice() {
            ["huragok", "f", number, action] => {
                let number: i64 = number.parse().unwrap_or(0);
                self.ticket_form(cx, i, number, action);
            }
            ["huragok", "appeal", player, _about, proved] => self.appeal_sent(cx, i, player, *proved == "1"),
            ["huragok", "contact", "form"] => self.contact_sent(cx, i),
            ["huragok", "reportmsg", channel, message] => self.message_report_sent(cx, i, channel, message),
            ["huragok", "s", ..] => self.panel_form(cx, i, &parts[2..]),
            ["huragok", "power", rest @ ..] => self.power_pressed(cx, i, rest),
            _ => self.answer(cx, i, "That form is from before: it does nothing now.", None),
        }
    }

    // ---- choices as someone types ------------------------------------------------------------------------------

    fn autocomplete(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let Some((option, typed)) = i.focused() else { return };
        if matches!(i.name().as_str(), "stats" | "leaderboard") {
            let choices = self.stats_choices(cx, &option, &typed);
            let call = Call::new(Method::Post, format!("interactions/{}/{}/callback", i.id, i.token), Some(json!({"type": 8, "data": {"choices": choices}}))).without_token();
            self.put(cx, Queued::new(call, Priority::Answer, format!("interaction:{}", i.id), "choices as someone types", Then::Nothing));
            return;
        }
        if option == "rule" {
            let choices = self.rule_choices(cx, i, &typed);
            self.callback(cx, i, answer::CHOICES, json!({"choices": choices}), None);
            return;
        }
        let mut choices: Vec<Value> = Vec::new();
        if option == "player" || option == "who" {
            // How each stands is staff's to know: below them (`/report` is anyone's), the names alone
            let staff = self.rank_of(cx, i) >= Rank::Probationary;
            for (label, player) in self.player_choices(cx, &self.game_word(&i.name()), &typed, staff) {
                let value = self.opaque(&player);
                choices.push(json!({"name": cut(&label, 100), "value": value}));
            }
        }
        choices.truncate(25);
        self.callback(cx, i, answer::CHOICES, json!({"choices": choices}), None);
    }

    /// The word lists offered as staff type a strike's list (`/strike`) or the strikes to clear (`/clearstrikes`), as
    /// the word list is now. A strike: each list a strike does something on, with what its strikes do (what one would
    /// do to them now, once they're picked), then `name`. Clearing: the lists they have strikes on (every list before
    /// anyone's picked), then `all`. `name` and `all` are always there, however many lists; only staff are offered any.
    fn rule_choices(&self, cx: &Cx<'_>, i: &Interaction, typed: &str) -> Vec<Value> {
        if self.rank_of(cx, i) < Rank::Probationary {
            return Vec::new();
        }
        let renamed = self.settings.table("commands.names");
        let named = |game: &str| {
            renamed.get(game).and_then(Value::as_str).map(slash_name).unwrap_or_else(|| NAMED_FOR_DISCORD.iter().find(|(g, _)| *g == game).map_or_else(|| game.to_owned(), |(_, d)| (*d).to_owned()))
        };
        let striking = i.name() == named("strike");
        let typed = typed.trim().to_lowercase();
        let live = vergil::Book::new(cx.db).rules().map(|(live, _)| live).unwrap_or_default();
        let player = self.find_one(cx, &self.meant(&i.option("player"))).map(|(id, _)| id);
        let key = player.as_deref().and_then(|p| store::player_key(cx.db, p, "", cx.clock.wall));
        // Their strikes standing on a rule
        let standing = |rule: i64| -> u32 {
            key.and_then(|key| {
                cx.db
                    .query_row(
                        "SELECT COUNT(*) FROM strikes WHERE player = ?1 AND rule = ?2 AND pardoned IS NULL AND dry_run = 0 AND (expires IS NULL OR expires > ?3)",
                        db::rusqlite::params![key, rule, cx.clock.wall],
                        |r| r.get::<_, u32>(0),
                    )
                    .ok()
            })
            .unwrap_or(0)
        };
        let mut lists: Vec<(String, String)> = Vec::new();
        let last: (String, String) = if striking {
            for rule in live.iter().filter(|r| !r.report_only && !r.steps.is_empty()) {
                let what = match (key, rule.next(standing(rule.id))) {
                    (Some(_), vergil::Next::Strike { number, does, .. }) => format!("Strike {number}: {}", does.describe()),
                    _ => rule.ladder().join("; "),
                };
                lists.push((rule.name.clone(), format!("{} · {what}", rule.name)));
            }
            ("name".to_owned(), "name · ban the name they're using".to_owned())
        } else {
            let mut total = 0;
            for rule in &live {
                let held = standing(rule.id);
                total += held;
                if key.is_none() {
                    lists.push((rule.name.clone(), rule.name.clone()));
                } else if held > 0 {
                    lists.push((rule.name.clone(), format!("{} · {held} strike{}", rule.name, if held == 1 { "" } else { "s" })));
                }
            }
            ("all".to_owned(), if key.is_some() { format!("all · every strike they have ({total})") } else { "all · every strike they have".to_owned() })
        };
        let wanted = |value: &str| typed.is_empty() || value.contains(&typed);
        let mut choices: Vec<Value> = lists.into_iter().filter(|(value, _)| wanted(value)).take(24).map(|(value, label)| json!({"name": cut(&label, 100), "value": value})).collect();
        if wanted(&last.0) {
            choices.push(json!({"name": cut(&last.1, 100), "value": last.0}));
        }
        choices
    }

    /// Who a command can do anything to, with what's typed in their name or at the start of their ID, or as the
    /// search reads it (`team:red`, `server:alpha`, `id:1a2b`; `vergil::search`, as the window and the game read it):
    /// (their tag and how they stand, their player ID). A lift offers only who it could lift, an act leaves out who it
    /// already stands for; who's on comes first; who's been here is searched once two letters are typed, by the names
    /// they had too. **A name a typo or two away is offered last, marked "near the name typed"**, never acted on unless
    /// picked. A whole player ID is always answered, saying how they stand, as whoever typed it knows who they mean.
    /// Anyone can still be typed in: the command says why not. **Below staff** (`staff` false: `/report` is anyone's)
    /// the list says nothing of how anyone stands: their tags alone, nobody left out or picked by it (a shadow mute
    /// is the one a player isn't told of; audit 2026-12-07, C2).
    fn player_choices(&self, cx: &Cx<'_>, command: &str, typed: &str, staff: bool) -> Vec<(String, String)> {
        let raw = typed.trim();
        let typed = raw.to_lowercase();
        let whole = vergil::tag::is_player_id(&typed);
        let terms = vergil::search::terms(raw);
        let only: &[&str] = if staff { ONLY_IF.iter().find(|(c, _)| *c == command).map_or(&[], |(_, w)| *w) } else { &[] };
        let unless: &[&str] = if staff { UNLESS.iter().find(|(c, _)| *c == command).map_or(&[], |(_, w)| *w) } else { &[] };
        let fits = |stands: &Stands| whole || ((only.is_empty() || only.iter().any(|w| stands.has(w))) && !unless.iter().any(|w| stands.has(w)));
        let said = |stands: &Stands, tag: String| if staff { stands.said(&tag) } else { tag };
        // As typed (the name holding it, the ID's start) or as the search reads it (`team:red`, `server:`, `id:`): 0. A
        // name a typo or two away (vergil::search, as the window and the game find one): its edits, offered after
        // everyone found as typed and marked so, never acted on unless picked (decided 3 December 2026)
        let score = |id: &str, name: &str, names: &[String], team: &str, server: &str| -> Option<usize> {
            if typed.is_empty() || name.to_lowercase().contains(&typed) || id.starts_with(&typed) {
                return Some(0);
            }
            if whole {
                return None;
            }
            vergil::search::score(&terms, &vergil::search::Searched { name, names, tag: "", team, server, id })
        };
        let mut seen = std::collections::HashSet::new();
        let mut found: Vec<(String, String)> = Vec::new();
        let mut near: Vec<(usize, String, String)> = Vec::new();
        if only.is_empty() || whole {
            let on: Vec<(String, String, String, u32, String)> = self
                .servers
                .values()
                .filter(|s| s.connected)
                .flat_map(|s| s.players.iter().map(move |p| (p.id.clone(), p.name.clone(), s.name.clone(), p.number, p.team.clone())))
                .collect();
            for (id, name, server, number, team) in on {
                let Some(edits) = score(&id, &name, &[], &team, &server) else { continue };
                if seen.insert(id.clone()) {
                    let stands = self.stands(cx, &id);
                    if fits(&stands) {
                        let label = said(&stands, crate::clean::label(&name, &id, &server, &format!("#{number}")));
                        if edits == 0 { found.push((label, id)) } else { near.push((edits, label, id)) }
                    }
                }
            }
        }
        let candidates: Vec<(String, String)> = if !only.is_empty() && !whole {
            self.who_might_stand(cx, only)
        } else if typed.chars().count() >= 2 {
            // Their whole name first, however many have it in theirs: "Bob" is never lost among thirty Bobbys
            let like = format!("%{}%", typed.replace(['%', '_'], ""));
            let mut listed: Vec<(String, String)> = cx
                .db
                .prepare("SELECT p.player_id, p.name FROM players p WHERE lower(p.name) LIKE ?1 OR p.player_id LIKE ?2 ORDER BY lower(p.name) = ?3 DESC, p.last_seen DESC LIMIT 100")
                .and_then(|mut s| s.query_map([like.as_str(), &format!("{typed}%"), typed.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            // Then whoever the search finds besides: by a name they had, or a name a typo or two away
            if !whole {
                let book = vergil::Book::new(cx.db);
                for key in book.search_keys(&terms, 50).unwrap_or_default() {
                    if let Ok(Some(player)) = book.player_at(key)
                        && !listed.iter().any(|(id, _)| *id == player.id)
                    {
                        listed.push((player.id, player.name));
                    }
                }
            }
            listed
        } else {
            Vec::new()
        };
        let book = vergil::Book::new(cx.db);
        for (id, name) in candidates {
            if found.len() >= 25 {
                break;
            }
            if seen.contains(&id) {
                continue;
            }
            let edits = score(&id, &name, &[], "", "").or_else(|| {
                let key = book.player(&id).ok().flatten()?.key;
                let names = book.other_names(key, 6).unwrap_or_default();
                score(&id, &name, &names, "", "")
            });
            let Some(edits) = edits else { continue };
            seen.insert(id.clone());
            let stands = self.stands(cx, &id);
            if fits(&stands) {
                let label = said(&stands, crate::clean::label(&name, &id, "", ""));
                if edits == 0 { found.push((label, id)) } else { near.push((edits, label, id)) }
            }
        }
        // The near ones last, nearest first
        near.sort_by_key(|(edits, _, _)| *edits);
        for (_, label, id) in near {
            if found.len() >= 25 {
                break;
            }
            found.push((format!("{label} · near the name typed"), id));
        }
        if whole && found.is_empty() {
            found.push((format!("That player ID {}", vergil::tag::short_id(&typed)), typed.clone()));
        }
        found
    }

    /// How a player stands now, for a list of who to act on.
    fn stands(&self, cx: &Cx<'_>, player: &str) -> Stands {
        let standing = self.standing(cx, player);
        let now = cx.clock.wall;
        let key = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key);
        let any = |sql: &str| key.is_some_and(|key| cx.db.query_row(sql, db::rusqlite::params![key, now], |_| Ok(())).is_ok());
        let rank: Option<String> = key.and_then(|key| cx.db.query_row("SELECT rank FROM ranks WHERE player = ?1 AND rank != 'faculty'", [key], |r| r.get(0)).ok());
        Stands {
            banned: standing.banned,
            kicked: standing.kicked,
            muted: standing.muted,
            novoted: any("SELECT 1 FROM no_votes WHERE player = ?1 AND lifted IS NULL AND (until IS NULL OR until > ?2)"),
            struck: any("SELECT 1 FROM strikes WHERE player = ?1 AND pardoned IS NULL AND dry_run = 0 AND (expires IS NULL OR expires > ?2)"),
            rank,
        }
    }

    /// Who might stand one of these ways, the latest first: (player ID, name). Only who to ask about: how they stand
    /// now is [`Bot::stands`]'s.
    fn who_might_stand(&self, cx: &Cx<'_>, wanted: &[&str]) -> Vec<(String, String)> {
        let now = cx.clock.wall;
        let mut found: Vec<(String, String)> = Vec::new();
        let mut add = |sql: &str| {
            let rows: Vec<(String, String)> = cx
                .db
                .prepare(sql)
                .and_then(|mut s| s.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            for row in rows {
                if !found.iter().any(|(id, _)| *id == row.0) {
                    found.push(row);
                }
            }
        };
        if wanted.iter().any(|w| matches!(*w, "banned" | "kicked")) {
            add("SELECT p.player_id, p.name FROM standing s JOIN players p ON p.id = s.player WHERE s.kind IN ('ban', 'kick') AND s.lifted IS NULL AND (s.expires IS NULL OR s.expires > ?1) GROUP BY p.id ORDER BY MAX(s.id) DESC LIMIT 300");
        }
        if wanted.contains(&"muted") {
            add("SELECT p.player_id, p.name FROM mutes m JOIN players p ON p.id = m.player WHERE m.lifted IS NULL AND (m.ends IS NULL OR m.ends > ?1) GROUP BY p.id ORDER BY MAX(m.id) DESC LIMIT 300");
        }
        if wanted.contains(&"novoted") {
            add("SELECT p.player_id, p.name FROM no_votes n JOIN players p ON p.id = n.player WHERE n.lifted IS NULL AND (n.until IS NULL OR n.until > ?1) GROUP BY p.id ORDER BY MAX(n.id) DESC LIMIT 300");
        }
        if wanted.contains(&"struck") {
            add("SELECT p.player_id, p.name FROM strikes s JOIN players p ON p.id = s.player WHERE s.pardoned IS NULL AND s.dry_run = 0 AND (s.expires IS NULL OR s.expires > ?1) GROUP BY p.id ORDER BY MAX(s.id) DESC LIMIT 300");
        }
        if wanted.contains(&"ranked") {
            add("SELECT p.player_id, p.name FROM ranks r JOIN players p ON p.id = r.player WHERE r.rank != 'faculty' AND ?1 IS NOT NULL ORDER BY r.time DESC LIMIT 300");
        }
        found
    }

    // ---- /huragok ------------------------------------------------------------------------------------------------

    fn huragok_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        match i.subcommand().as_str() {
            "claim" => self.claim(cx, i),
            "check" => {
                // Before anyone's faculty, the Discord's owner may look (what to do first is the claim)
                let unclaimed_owner = self.settings.list("ranks.faculty").is_empty()
                    && self.facts.guild.as_ref().and_then(|g| g.owner_id.clone()).is_some_and(|owner| owner == i.who().id());
                if self.rank_of(cx, i) < Rank::Admin && !unclaimed_owner {
                    self.answer(cx, i, "That's for admins and faculty.", None);
                    return;
                }
                let text = self.check(cx);
                self.look_answer(cx, i, &text);
            }
            "test" => {
                if self.rank_of(cx, i) < Rank::Faculty {
                    self.answer(cx, i, "That's for faculty.", None);
                    return;
                }
                let text = self.test_posts(cx);
                self.done_answer(cx, i, &text);
            }
            "setup" => {
                if self.rank_of(cx, i) < Rank::Faculty {
                    self.answer(cx, i, "Setting the bot up is for faculty: claim it first, with /huragok claim and the code Huragok gives you.", None);
                    return;
                }
                let body = self.panel(cx, "home");
                self.answer_with(cx, i, body, None);
            }
            _ => self.answer(cx, i, "/huragok claim, check, test or setup.", None),
        }
    }

    /// A one-time code made in Huragok (the GUI or `huragok discord claim`): whoever types it becomes faculty, and
    /// the Discord it's typed in is the bot's. Codes compared without leaking how much matched; wrong ones counted per
    /// person, before comparing, so guessing runs out and nobody can burn it for whoever it's for.
    pub fn new_claim_code(&mut self, cx: &Cx<'_>) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let mut hasher = Sha256::new();
        hasher.update(format!("{:?}{}{}", std::time::Instant::now(), cx.clock.wall, std::process::id()).as_bytes());
        hasher.update(self.choice_salt().as_bytes());
        let digest = hasher.finalize();
        let code: String = digest.iter().take(8).map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect();
        let stored = json!({"code": code, "expires": cx.clock.wall + CLAIM_SECONDS, "by": {}});
        let _ = store::set_secret(cx.db, "discord_claim", &stored.to_string(), cx.clock.wall);
        format!("{}-{}", &code[..4], &code[4..])
    }

    fn claim(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let typed = i.option("code").replace(['-', ' '], "").to_uppercase();
        let who = i.who().id();
        let Some(stored) = store::secret(cx.db, "discord_claim").and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
            self.answer(cx, i, "There's no claim code waiting: make one in Huragok first (the Discord page, or `huragok discord claim`).", None);
            return;
        };
        if stored.get("expires").and_then(Value::as_i64).unwrap_or(0) < cx.clock.wall {
            let _ = store::forget_secret(cx.db, "discord_claim");
            self.answer(cx, i, "That code has run out: make another in Huragok.", None);
            return;
        }
        let tries = stored.get("by").and_then(|b| b.get(&who)).and_then(Value::as_i64).unwrap_or(0);
        if tries >= CLAIM_TRIES {
            self.answer(cx, i, "That's too many wrong codes from you: ask the host for a new one.", None);
            return;
        }
        let code = stored.get("code").and_then(Value::as_str).unwrap_or("");
        if !same(typed.as_bytes(), code.as_bytes()) {
            let mut stored = stored.clone();
            stored["by"][&who] = json!(tries + 1);
            let _ = store::set_secret(cx.db, "discord_claim", &stored.to_string(), cx.clock.wall);
            self.log(Level::Warning, format!("Discord: a wrong claim code ({} of {CLAIM_TRIES} from them)", tries + 1));
            self.answer(cx, i, "That isn't the code.", None);
            return;
        }
        let _ = store::forget_secret(cx.db, "discord_claim");
        let mut faculty = self.settings.list("ranks.faculty");
        if !faculty.contains(&who) {
            faculty.push(who.clone());
        }
        let _ = store::set_setting(cx.db, "ranks.faculty", &json!(faculty), cx.clock.wall);
        if let Some(guild) = &i.guild_id {
            let _ = store::set_setting(cx.db, "guild", &json!(guild), cx.clock.wall);
        }
        let who_shown = self.who(cx, i);
        self.audit(cx, "audit-setup", &say(&self.settings, "audit.claim", &[("who", who_shown.as_str())]));
        self.reload(cx, false);
        self.done_answer(cx, i, "Claimed: you're faculty of this bot, and this is its Discord. `/huragok setup` sets the rest up.");
    }

    // ---- commands ------------------------------------------------------------------------------------------------

    fn case_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if let Some(why) = crate::ranks::own_refused(cx.db, self.rank_of(cx, i), "/case") {
            self.answer(cx, i, &why, None);
            return;
        }
        let number: i64 = i.option("number").trim().trim_start_matches('#').parse().unwrap_or(0);
        let row: Option<CaseRow> = cx
            .db
            .query_row(
                "SELECT a.time, a.kind, p.player_id, a.by_name, a.by_member, a.source, a.reason, a.duration, a.dry_run, a.ok, a.server, a.evidence
                 FROM actions a LEFT JOIN players p ON p.id = a.player WHERE a.id = ?1",
                [number],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, i64>(8)? != 0, r.get::<_, i64>(9)? != 0, r.get(10)?, r.get(11)?)),
            )
            .ok();
        let Some((time, kind, player, by, member, source, reason, duration, dry, ok, server, evidence)) = row else {
            self.look_answer(cx, i, &format!("There's no case {number}."));
            return;
        };
        let shown = if kind == "ban" && duration.is_some() { "kick" } else { kind.as_str() };
        let player = player.unwrap_or_default();
        let mut lines = vec![format!("**Case {number}**: {shown} of {} <t:{time}:R>", self.tag(cx, &player, "", false))];
        if source == vergil::action::RULE_SOURCE {
            // An event rule's: said as a rule's (its reason names the rule), never Huragok's name as if a person acted
            lines.push(format!("By {}", vergil::action::BY_A_RULE));
        } else {
            lines.push(format!("By {}{}", self.actor(cx, &by, member.as_deref()), if source.is_empty() { String::new() } else { format!(" ({source})") }));
        }
        if let Some(d) = duration {
            lines.push(format!("For {}", vergil::time::describe_time(d as u64)));
        }
        let reason = vergil::action::plain_kick_reason(&reason);
        if !reason.is_empty() {
            lines.push(format!("Why: {}", clean(&reason)));
        }
        if let Some(server) = server {
            lines.push(format!("Given on {}", clean(&self.server_name(cx, server))));
        }
        if let Some(evidence) = evidence.filter(|e| !e.is_empty()) {
            lines.push(format!("Evidence: {}", clean(&evidence)));
        }
        if dry {
            lines.push("A dry run: only recorded".to_owned());
        }
        if !ok {
            lines.push("The server didn't take it".to_owned());
        }
        let text = crate::ranks::as_they_may_see(&self.settings, self.rank_of(cx, i), &lines.join("\n"), false);
        self.look_answer(cx, i, &text);
    }

    fn ticket_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if let Some(why) = crate::ranks::own_refused(cx.db, self.rank_of(cx, i), "/ticket") {
            self.answer(cx, i, &why, None);
            return;
        }
        let player = self.meant(&i.option("player"));
        let Some((id, name)) = self.find_one(cx, &player) else {
            self.answer(cx, i, &format!("Nobody called {} has been seen: pick from the list as you type.", clean_for(&player, false)), None);
            return;
        };
        let who = self.who(cx, i);
        match self.open_by_hand(cx, &who, &id, &name) {
            Some(number) => self.done_answer(cx, i, &format!("Opened {}.", say(&self.settings, "ticket.number", &[("number", &number.to_string())]))),
            None => self.answer(cx, i, "That reaches nobody: tickets-opened has no channel to go to (Messages, in /huragok setup).", None),
        }
    }

    /// What's open for staff: reports and calls, newest first.
    fn tickets_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if self.rank_of(cx, i) < Rank::Probationary {
            self.answer(cx, i, "That's for staff.", None);
            return;
        }
        let text = self.open_list(cx, true);
        self.look_answer(cx, i, &text);
    }

    pub(crate) fn open_list(&self, cx: &Cx<'_>, discord: bool) -> String {
        let open = store::tickets_where(cx.db, "t.state IN ('open', 'active') AND (t.kind LIKE 'reports-%' OR t.kind = 'calls-called')", &[]).unwrap_or_default();
        if open.is_empty() {
            return "Nothing's open.".to_owned();
        }
        let mut lines = vec![format!("{} open:", open.len())];
        for ticket in open.iter().rev().take(8) {
            let what = if ticket.kind == "calls-called" { "a call" } else { "a report" };
            let about = if ticket.player.is_empty() {
                String::new()
            } else if discord {
                format!(" on {}", self.tag(cx, &ticket.player, &ticket.player_name, false))
            } else {
                format!(" on {}", self.label(cx, &ticket.player, &ticket.player_name))
            };
            let link = ticket.places.as_ref().filter(|p| !p.message.is_empty() && discord).map(|p| format!(" ({})", self.link(p))).unwrap_or_default();
            let hand = if ticket.state == store::State::Active { " (in hand)" } else { "" };
            lines.push(format!("Ticket {}: {what}{about}, {} ago{hand}{link}", ticket.id, vergil::time::describe_time((cx.clock.wall - ticket.opened).max(1) as u64)));
        }
        if open.len() > 8 {
            lines.push(format!("…and {} more", open.len() - 8));
        }
        lines.join("\n")
    }

    /// `/status [server]`: anyone may ask, and the answer is theirs alone.
    fn status_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let named = i.option("server");
        let named = named.trim();
        if !named.is_empty() && !self.servers.values().any(|s| s.name.eq_ignore_ascii_case(named)) {
            self.answer(cx, i, &format!("There's no server called {} here.", clean(named)), None);
            return;
        }
        let mut lines = Vec::new();
        for server in self.servers.values().filter(|s| named.is_empty() || s.name.eq_ignore_ascii_case(named)) {
            let players = if server.connected { format!("{}/{}", server.players.len(), server.max) } else { "?".to_owned() };
            let game = [server.map.as_str(), server.mode.as_str()].iter().filter(|p| !p.is_empty()).map(|p| clean(p)).collect::<Vec<_>>().join(" · ");
            lines.push(format!("**{}**: {} · {players}{}", clean(&server.name), clean(&server.state), if game.is_empty() { String::new() } else { format!(" · {game}") }));
        }
        if lines.is_empty() {
            lines.push("No servers yet.".to_owned());
        }
        let _ = cx;
        self.look_answer(cx, i, &lines.join("\n"));
    }

    /// Staff on the servers now.
    pub(crate) fn mods_on(&self, cx: &Cx<'_>) -> String {
        let book = vergil::Book::new(cx.db);
        let mut on = Vec::new();
        for server in self.servers.values().filter(|s| s.connected) {
            for p in &server.players {
                if book.rank_by_id(&p.id).is_ok_and(|r| r >= Rank::Moderator) {
                    on.push(crate::clean::label(&p.name, &p.id, &server.name, &format!("#{}", p.number)));
                }
            }
        }
        on.sort();
        if on.is_empty() { "No staff are in a game just now.".to_owned() } else { format!("Staff on now: {}", on.join(", ")) }
    }

    /// One player by what was typed or picked: a whole ID, the start of one, or a name (now or before). `None` when it
    /// isn't one player.
    pub(crate) fn find_one(&self, cx: &Cx<'_>, typed: &str) -> Option<(String, String)> {
        let found = self.find_some(cx, typed);
        if found.len() == 1 { found.into_iter().next() } else { None }
    }

    /// Everyone a name (or the start of an ID) could be, up to 3: more than one is never guessed between.
    pub(crate) fn find_some(&self, cx: &Cx<'_>, typed: &str) -> Vec<(String, String)> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Vec::new();
        }
        let lower = typed.to_lowercase();
        if vergil::tag::is_player_id(&lower) {
            let name = self.name_of(cx, &lower, "");
            return vec![(lower, name)];
        }
        if vergil::tag::is_id_start(&lower) {
            cx.db
                .prepare("SELECT player_id, name FROM players WHERE player_id LIKE ?1 LIMIT 3")
                .and_then(|mut s| s.query_map([format!("{lower}%")], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default()
        } else {
            let folded = vergil::text::plain_name(typed);
            cx.db
                .prepare("SELECT DISTINCT p.player_id, p.name FROM player_names n JOIN players p ON p.id = n.player WHERE n.folded = ?1 LIMIT 3")
                .and_then(|mut s| s.query_map([folded], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default()
        }
    }

    /// An in-game command from Discord, run through Vergil as the member.
    fn game_command_from_discord(&mut self, cx: &Cx<'_>, i: &Interaction, name: &str) {
        let word = self.game_word(name);
        let Some(spec) = vergil::command::find_spec(&word) else {
            self.answer(cx, i, "That command isn't one any more.", None);
            return;
        };
        let mut words: Vec<String> = Vec::new();
        // A mute's pick (P15, decided 3 December 2026): its kind handed over as a form's
        let kind = vergil::MuteKind::parse(&i.option("silence")).unwrap_or_default();
        for b in boxes_of(spec.name, spec.usage) {
            let value = i.option(b.name);
            if value.trim().is_empty() || b.name == "silence" {
                continue;
            }
            let value = if b.player { self.meant(&value) } else { value };
            // The time box is one word Vergil reads as a time (the audit of 7 December 2026, A1): "2 days" is 2d, as a
            // ticket card's forms read it, and what isn't a time (nor a word the usage offers there: gameover, off) is
            // refused, never left to be read as the reason's start ("2 days" banned for good)
            let value = match b.name {
                "time" => match crate::moderation::how_long(&value) {
                    Some(time) if !time.is_empty() => time,
                    _ if offered_for_time(spec.usage, &value) => value.trim().to_lowercase(),
                    _ => {
                        self.answer(cx, i, &format!("'{}' isn't a time: 30m, 2h, 7d (perm: for good). Nothing was done.", clean(value.trim())), None);
                        return;
                    }
                },
                _ => value,
            };
            words.push(match b.name {
                "reason" if !value.starts_with('"') => format!("\"{}\"", value.trim()), // a reason is only a reason
                "player" if value.contains(' ') && !value.contains('"') => format!("\"{}\"", value.trim()),
                _ => value.trim().to_owned(),
            });
        }
        let typed = i.option("server");
        let mut server = (!typed.is_empty()).then(|| self.servers.values().find(|s| s.name.eq_ignore_ascii_case(&typed)).map(|s| s.id)).flatten();
        if ON_ONE_SERVER.contains(&word.as_str()) && server.is_none() {
            // Which server is never guessed, nor done to all of them; with only the one, it's that one
            if typed.is_empty() && self.servers.len() == 1 {
                server = self.servers.values().next().map(|s| s.id);
            } else {
                let text = if typed.is_empty() {
                    let names: Vec<String> = self.servers.values().map(|s| clean(&s.name)).collect();
                    format!("Which server? Pick one from the list: {}.", names.join(", "))
                } else {
                    format!("There's no server called {}.", clean(&typed))
                };
                self.answer(cx, i, &text, self.lasts("done_minutes"));
                return;
            }
        }
        let member = self.as_member(cx, i, server);
        let cut_ids = self.rank_of(cx, i) < Rank::Admin;
        if ANSWERED_LATER.contains(&word.as_str()) {
            // "Thinking…" now, privately (Discord waits 3 seconds); the answer in its place once every server has said.
            // Never public, whatever commands.public says: it's about an address (C6)
            let lasts = self.lasts("done_minutes");
            self.callback(cx, i, answer::DEFERRED, json!({"flags": EPHEMERAL}), lasts);
            self.ask_vergil(member, &word, &words.join(" "), Asked::Later { interaction: Box::new(i.clone()), cut: cut_ids });
            return;
        }
        // Public by either name: the game's or the one it has here
        let public = self.settings.list("commands.public").iter().any(|p| *p == word || p == name);
        self.ask_vergil_as(member, &word, &words.join(" "), kind, Asked::Answer { interaction: Box::new(i.clone()), private: !public, cut: cut_ids });
    }

    /// The game's command a slash command here is (`lookup` may be `whois`, as `commands.names` says).
    fn game_word(&self, name: &str) -> String {
        let renamed = self.settings.table("commands.names");
        vergil::command::COMMANDS
            .iter()
            .map(|c| c.name)
            .find(|c| {
                let own = renamed.get(*c).and_then(Value::as_str).map(slash_name);
                let usual = NAMED_FOR_DISCORD.iter().find(|(g, _)| g == c).map_or_else(|| (*c).to_owned(), |(_, d)| (*d).to_owned());
                own.unwrap_or(usual) == name
            })
            .unwrap_or(name)
            .to_owned()
    }

    /// Vergil's answer to a command run as a member.
    pub(crate) fn vergil_answered(&mut self, cx: &Cx<'_>, then: Asked, reply: vergil::LocalReply) {
        match then {
            Asked::Answer { interaction, private, cut: cut_ids } => {
                // A refusal is the asker's alone, even on a public command
                let private = private || !reply.ok;
                let mut text = if reply.message.trim().is_empty() { if reply.ok { "Done.".to_owned() } else { "That didn't go through.".to_owned() } } else { reply.message.clone() };
                let here = interaction.name();
                text = as_named_here(&text, &self.game_word(&here), &here);
                if cut_ids || !private {
                    text = crate::clean::cut_ids(&text);
                }
                let shown = clean_for(&text, !private);
                if private && shown.chars().count() > MOST_SHOWN && self.comes_whole(&interaction) {
                    // The word lists and banned names come whole, over as many private messages as it takes
                    self.answer_in_pages(cx, &interaction, &shown);
                    return;
                }
                if shown.chars().count() > MOST_SHOWN {
                    // A long answer is a file, as a message holds 2,000 characters: no address in it either, and as a
                    // file doesn't format, nothing in it is escaped
                    let mut body = json!({"content": "It's long, so here's a file.", "allowed_mentions": {"parse": []}});
                    if private {
                        body["flags"] = json!(EPHEMERAL);
                    }
                    let file = crate::rest::File::new("answer.txt", crate::clean::no_addresses(&text).into_bytes());
                    let files = self.attach(&mut body, vec![file]);
                    let lasts = self.lasts(if private { "done_minutes" } else { "public_minutes" });
                    let call = Call::new(Method::Post, format!("interactions/{}/{}/callback", interaction.id, interaction.token), Some(json!({"type": answer::MESSAGE, "data": body}))).without_token().with_files(files);
                    let then = Then::Answered { token: interaction.token.clone(), lasts: lasts.map(|l| l.min(MOST_LASTS)) };
                    self.put(cx, Queued::new(call, Priority::Answer, format!("interaction:{}", interaction.id), "an answer to someone in Discord", then));
                    return;
                }
                let text = shown;
                if private {
                    self.done_answer(cx, &interaction, &text);
                } else {
                    let lasts = self.lasts("public_minutes");
                    let body = json!({"content": cut(&text, MOST_SHOWN), "allowed_mentions": {"parse": []}});
                    self.callback(cx, &interaction, answer::MESSAGE, body, lasts);
                }
            }
            Asked::Later { interaction, cut: cut_ids } => {
                let text = if reply.message.trim().is_empty() { "That didn't go through.".to_owned() } else { reply.message.clone() };
                let text = as_named_here(&text, &self.game_word(&interaction.name()), &interaction.name());
                let text = if cut_ids { crate::clean::cut_ids(&text) } else { text };
                let body = json!({"content": cut(&clean_for(&text, false), MOST_SHOWN), "allowed_mentions": {"parse": []}});
                let app = self.facts.application.clone();
                let call = Call::new(Method::Patch, format!("webhooks/{app}/{}/messages/@original", interaction.token), Some(body)).without_token();
                self.put(cx, Queued::new(call, Priority::Answer, format!("interaction:{}", interaction.id), "an answer to someone in Discord", Then::Nothing));
            }
            Asked::Button { interaction, ticket, action, after, cut: cut_ids, by } => self.button_answered(cx, &interaction, ticket, &action, after, cut_ids, &by, reply),
            Asked::Request { interaction, ticket, cut: cut_ids } => {
                // The request's own card closes as its decision is followed (`requests.decided`)
                self.show(cx, ticket);
                let text = if cut_ids { crate::clean::cut_ids(&reply.message) } else { reply.message.clone() };
                self.done_answer(cx, &interaction, &clean_for(&text, false));
            }
            Asked::Then { interaction, next } => {
                if reply.ok {
                    let (member, word, rest, then) = *next;
                    self.ask_vergil(member, &word, &rest, then);
                } else {
                    let said = if reply.message.trim().is_empty() { "That didn't go through." } else { reply.message.trim() };
                    let text = format!("{said} Nothing more was done.");
                    self.done_answer(cx, &interaction, &clean_for(&crate::clean::cut_ids(&text), false));
                }
            }
        }
    }

    // ---- the commands Discord holds ------------------------------------------------------------------------------

    /// Every command wanted now, as Discord takes them.
    pub(crate) fn command_list(&self) -> Vec<Value> {
        let staff = self.settings.text("commands.staff_permission");
        let staff_bits = match staff.as_str() {
            "manage_messages" => Some(1u64 << 13),
            "kick_members" => Some(1 << 1),
            "ban_members" => Some(1 << 2),
            "moderate_members" => Some(1 << 40),
            "manage_guild" => Some(1 << 5),
            "manage_roles" => Some(1 << 28),
            "administrator" => Some(1 << 3),
            _ => None,
        };
        let for_staff = |mut command: Value| {
            if let Some(bits) = staff_bits {
                command["default_member_permissions"] = json!(bits.to_string());
            }
            command
        };
        let string = |name: &str, description: &str, required: bool, autocomplete: bool| json!({"type": 3, "name": name, "description": description, "required": required, "autocomplete": autocomplete});
        let mut list = vec![json!({"type": 1, "name": "huragok", "description": "Huragok's bot: claim it, check it, test it, set it up", "options": [
            {"type": 1, "name": "claim", "description": "Become faculty of this bot, with the code Huragok gives you", "options": [string("code", "The code, from Huragok", true, false)]},
            {"type": 1, "name": "check", "description": "What's on, and what each thing still needs"},
            {"type": 1, "name": "test", "description": "A test post from each part, to see how they look"},
            {"type": 1, "name": "setup", "description": "Set the bot up: channels, ranks, what it does"}
        ]})];
        if self.settings.on("commands.enabled") {
            list.push(for_staff(json!({"type": 1, "name": "case", "description": "One case of the ledger, by its number", "options": [{"type": 4, "name": "number", "description": "The case's number", "required": true}]})));
            list.push(for_staff(json!({"type": 1, "name": "ticket", "description": "A ticket on a player: the buttons, any time", "options": [string("player", "Who: pick from the list as you type", true, true)]})));
            list.push(for_staff(json!({"type": 1, "name": "tickets", "description": "What's open for staff: reports and calls"})));
            let names: Vec<Value> = self.servers.values().take(25).map(|s| json!({"name": cut(&s.name, 100), "value": cut(&s.name, 100)})).collect();
            list.push(json!({"type": 1, "name": "status", "description": "The servers now", "options": [{"type": 3, "name": "server", "description": "Just this one", "required": false, "choices": names}]}));
            list.push(json!({"type": 1, "name": "mods", "description": "Which staff are on the servers now"}));
            list.push(for_staff(json!({"type": 1, "name": "server", "description": "A server's card: start, stop, restart", "options": [{"type": 3, "name": "server", "description": "Which server", "required": false, "choices": names}]})));
            if self.settings.get("commands.game_commands").as_bool().unwrap_or(true) {
                let hidden = self.settings.list("commands.hidden");
                let renamed = self.settings.table("commands.names");
                let server_names: Vec<Value> = self.servers.values().take(25).map(|s| json!({"name": cut(&s.name, 100), "value": cut(&s.name, 100)})).collect();
                for spec in vergil::command::COMMANDS {
                    // The bot's own /stats is the one offered, and only while the stats are on (two of a name: Discord
                    // refuses both; with the stats off, the host doesn't want them here at all)
                    let own = spec.name == "stats";
                    let name = renamed
                        .get(spec.name)
                        .and_then(Value::as_str)
                        .map(slash_name)
                        .unwrap_or_else(|| NAMED_FOR_DISCORD.iter().find(|(g, _)| *g == spec.name).map_or_else(|| spec.name.to_owned(), |(_, d)| (*d).to_owned()));
                    // Hidden by either name: the game's (rules) or the one it has here (bannedwords)
                    // Not built yet (its rank is set already, D45): not offered here either
                    if own || spec.later.is_some() || NOT_FROM_DISCORD.contains(&spec.name) || hidden.iter().any(|h| h == spec.name || *h == name) {
                        continue;
                    }
                    if OWN.contains(&name.as_str()) || name.is_empty() {
                        continue;
                    }
                    let mut options: Vec<Value> = boxes_of(spec.name, spec.usage)
                        .into_iter()
                        .map(|b| {
                            let mut option = string(b.name, b.description, b.required, b.player || b.name == "rule");
                            if b.name == "team" {
                                option["choices"] = vergil::command::TEAMS.iter().map(|t| json!({"name": t, "value": t})).collect();
                            }
                            if b.name == "silence" {
                                option["choices"] = json!([{"name": "voice only", "value": "voice"}, {"name": "text only", "value": "text"}]);
                            }
                            option
                        })
                        .collect();
                    if ON_ONE_SERVER.contains(&spec.name) && !server_names.is_empty() {
                        options.insert(0, json!({"type": 3, "name": "server", "description": "Which server", "required": true, "choices": server_names}));
                    }
                    let command = json!({"type": 1, "name": name, "description": cut(spec.help, 100), "options": options});
                    list.push(if spec.rank >= Rank::Probationary { for_staff(command) } else { command });
                }
            }
        }
        if self.settings.on("notes.enabled") {
            let sub = |name: &str, description: &str, options: Vec<Value>| json!({"type": 1, "name": name, "description": description, "options": options});
            let who = || string("player", "Who: pick from the list as you type", true, true);
            list.push(for_staff(json!({"type": 1, "name": "note", "description": "Notes on a player, shared by staff, shown on their cards", "options": [
                sub("add", "Write a note on a player", vec![who(), string("text", "The note", true, false), json!({"type": 4, "name": "days", "description": "Days until it's dropped (0: never). Empty: the usual", "required": false, "min_value": 0, "max_value": 3650})]),
                sub("list", "What staff have written about a player", vec![who()]),
                sub("remove", "Take a note away, by its number", vec![json!({"type": 4, "name": "number", "description": "The note's number: /note list says", "required": true, "min_value": 1})]),
            ]})));
            list.push(for_staff(json!({"type": 1, "name": "flag", "description": "Flags on a player (a watched one says when they join)", "options": [
                sub("list", "The flags on a player", vec![who()]),
                sub("set", "Flag a player", vec![who(), string("flag", "Which: one of the host's flags", true, false), string("why", "Why, for the other staff", false, false)]),
                sub("clear", "Take a flag off a player", vec![who(), string("flag", "Which", true, false)]),
            ]})));
        }
        if self.settings.on("reports.enabled") && self.settings.list("reports.from").iter().any(|f| f == "discord") {
            list.push(json!({"type": 1, "name": "report", "description": "Tell the staff about a player", "options": [string("player", "Who", true, true), string("why", "What they did", false, false), json!({"type": 11, "name": "proof", "description": "A clip or a screenshot", "required": false})]}));
            if self.settings.get("reports.right_click").as_bool().unwrap_or(true) {
                list.push(json!({"type": 3, "name": "Report message"}));
            }
        }
        if self.settings.on("appeals.enabled") {
            list.push(json!({"type": 1, "name": "appeal", "description": "Ask the staff to lift what's against you", "options": [string("who", "Your name in game, your player ID, or the code from your ban's message", true, false)]}));
        }
        list.extend(self.side_commands());
        if self.settings.on("notify.enabled") {
            let server = |required: bool| json!({"type": 3, "name": "server", "description": "Which server: any, if you leave it out", "required": required, "choices": self.servers.values().take(25).map(|s| json!({"name": cut(&s.name, 100), "value": cut(&s.name, 100)})).collect::<Vec<_>>()});
            list.push(json!({"type": 1, "name": "notify", "description": "Get pinged when a server fills up or a game type starts", "options": [
                {"type": 1, "name": "players", "description": "Get pinged when a server reaches this many players", "options": [{"type": 4, "name": "count", "description": "How many players", "required": true, "min_value": 1, "max_value": 128}, server(false)]},
                {"type": 1, "name": "game", "description": "Get pinged when a game type starts", "options": [{"type": 3, "name": "mode", "description": "The game type, or a word from it: Slayer, Infection", "required": true, "min_length": 2, "max_length": 60}, server(false)]},
                {"type": 1, "name": "list", "description": "What you've asked to be told"},
                {"type": 1, "name": "stop", "description": "Stop all of them"},
            ]}));
        }
        if self.settings.on("stats.enabled") {
            let periods: Vec<Value> = [stats::boards::Period::All, stats::boards::Period::Season, stats::boards::Period::Month, stats::boards::Period::Week, stats::boards::Period::Day]
                .iter()
                .map(|p| json!({"name": crate::standings::period_words(*p), "value": p.word()}))
                .collect();
            list.push(json!({"type": 1, "name": "stats", "description": "A player's service record on these servers", "options": [string("player", "Their name in game. Left out: yours, once you've linked (!link in game)", false, true)]}));
            list.push(json!({"type": 1, "name": "leaderboard", "description": "The best on these servers at anything they count", "options": [
                string("stat", "What's counted: kills, K/D, wins, a medal, a weapon…", false, true),
                {"type": 3, "name": "period", "description": "Over how long", "required": false, "choices": periods},
                string("server", "One server's games", false, true),
                string("map", "One map's games", false, true),
                string("mode", "One kind of game", false, true),
                {"type": 4, "name": "season", "description": "A past season's, by its number", "required": false, "min_value": 1},
            ]}));
        }
        if self.settings.on("link.enabled") {
            list.push(json!({"type": 1, "name": "link", "description": "Your player in game, linked to you here", "options": [string("code", "The code !link told you in game", false, false), {"type": 3, "name": "show", "description": "How you show on the stats", "required": false, "choices": [{"name": "my name here", "value": "discord"}, {"name": "my name in game", "value": "game"}, {"name": "both", "value": "both"}]}]}));
            list.push(json!({"type": 1, "name": "unlink", "description": "Undo a link", "options": [{"type": 6, "name": "member", "description": "Someone else's (admins)", "required": false}]}));
        }
        list
    }

    /// The commands registered where they changed, at most 4 times in 120 s: each guild's list overwritten whole. In
    /// its own Discord; until one is picked, in every Discord it's in (so `/huragok claim` is there to type, as the
    /// Python version did); once one is, taken out of the others it was registered in.
    pub(crate) fn register_commands(&mut self, cx: &Cx<'_>) {
        let app = self.facts.application.clone();
        let mine = self.settings.guild();
        let places: Vec<String> = if mine.is_empty() {
            self.facts.guilds.keys().cloned().collect()
        } else {
            self.facts.guild.as_ref().map(|g| g.id.clone()).into_iter().collect()
        };
        if places.is_empty() || app.is_empty() {
            return;
        }
        let now = cx.clock.mono;
        while self.registrations.front().is_some_and(|at| now.duration_since(*at) >= REGISTRATION_WINDOW) {
            self.registrations.pop_front();
        }
        self.commands_due = false;
        let list = self.command_list();
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&list).unwrap_or_default()));
        for guild in places {
            let kept = store::post(cx.db, &format!("commands:{guild}")).ok().flatten().and_then(|(_, v, _)| v);
            if kept.as_deref() == Some(digest.as_str()) {
                // Read back: removing the bot deletes them, and says nothing
                let call = Call::get(format!("applications/{app}/guilds/{guild}/commands"));
                let key = format!("commands-read:{guild}");
                self.put(cx, Queued::new(call, Priority::Status, "commands", "reading the slash commands back", Then::Registrations { guild }).keyed(key));
                continue;
            }
            if self.registrations.len() >= REGISTRATIONS {
                self.commands_due = true; // the rest when the window allows
                continue;
            }
            self.registrations.push_back(now);
            let call = Call::new(Method::Put, format!("applications/{app}/guilds/{guild}/commands"), Some(Value::Array(list.clone())));
            let key = format!("commands:{guild}");
            self.put(cx, Queued::new(call, Priority::Status, "commands", "registering the slash commands", Then::Registered { guild, digest: digest.clone() }).keyed(key));
        }
        if mine.is_empty() {
            return;
        }
        // The bot moved on: it leaves none behind
        for (key, _) in store::posts_like(cx.db, "commands:").unwrap_or_default() {
            let guild = key.trim_start_matches("commands:").to_owned();
            if guild == mine || self.registrations.len() >= REGISTRATIONS {
                continue;
            }
            self.registrations.push_back(now);
            let _ = store::forget_post(cx.db, &key);
            let call = Call::new(Method::Put, format!("applications/{app}/guilds/{guild}/commands"), Some(Value::Array(Vec::new())));
            self.put(cx, Queued::new(call, Priority::Status, "commands", "taking the slash commands out of a Discord it's left", Then::Nothing).keyed(key));
        }
    }

    /// What Discord holds, read back: when it isn't what's wanted, registered again.
    pub(crate) fn registrations_read(&mut self, cx: &Cx<'_>, guild: &str, data: &Value) {
        let there: Vec<(i64, String)> = data.as_array().map(|a| a.iter().map(|c| (c.get("type").and_then(Value::as_i64).unwrap_or(1), c.get("name").and_then(Value::as_str).unwrap_or("").to_owned())).collect()).unwrap_or_default();
        let wanted: Vec<(i64, String)> = self.command_list().iter().map(|c| (c.get("type").and_then(Value::as_i64).unwrap_or(1), c.get("name").and_then(Value::as_str).unwrap_or("").to_owned())).collect();
        let mut there_sorted = there.clone();
        there_sorted.sort();
        let mut wanted_sorted = wanted;
        wanted_sorted.sort();
        if there_sorted != wanted_sorted {
            let _ = store::forget_post(cx.db, &format!("commands:{guild}"));
            self.commands_due = true;
        }
    }

    /// The bot's own command typed in game: what to tell them.
    pub(crate) fn game_command(&mut self, cx: &Cx<'_>, ask: &vergil::BotAsk) -> String {
        match ask.word.as_str() {
            "calladmin" => {
                if self.call(cx, ask.server, &ask.id, &ask.name, &ask.rest) {
                    lore::callout("request", "The staff have been told on Discord.").unwrap_or_default()
                } else {
                    "That can't reach anyone just now: you've called a moment ago, or calls aren't set up here.".to_owned()
                }
            }
            "report" => self.report_in_game(cx, ask),
            "reports" => self.open_list(cx, false),
            "mods" => self.mods_on(cx),
            "link" => self.link_code(cx, ask),
            "side" | "togglesides" => self.side_in_game(cx, ask),
            _ => String::new(),
        }
    }

    /// An audit line (`feed.audit`): what someone did to the bot's setup, a note, a link.
    pub(crate) fn audit(&mut self, cx: &Cx<'_>, kind: &str, text: &str) {
        let card = crate::card::Card::new(kind, text.to_owned(), crate::texts::heading(&self.settings, "citizens", "Audit"), lore::Part::Huragok);
        self.deliver(cx, card);
    }

    /// The name a game command has here: the host's own, or the usual (`rules` is `bannedwords`).
    fn discord_name(&self, game: &str) -> String {
        let renamed = self.settings.table("commands.names");
        renamed.get(game).and_then(Value::as_str).map(slash_name).unwrap_or_else(|| NAMED_FOR_DISCORD.iter().find(|(g, _)| *g == game).map_or_else(|| game.to_owned(), |(_, d)| (*d).to_owned()))
    }

    /// The lists that come whole however long they are: the word lists and the banned names.
    fn comes_whole(&self, i: &Interaction) -> bool {
        let name = i.name();
        ["rules", "bannames"].iter().any(|game| self.discord_name(game) == name)
    }

    /// A long private answer over as many messages as it takes, each private: the first is the answer, the rest
    /// follow it in order (one at a time, as one interaction's requests go). Never a file: it's to read there.
    fn answer_in_pages(&mut self, cx: &Cx<'_>, i: &Interaction, text: &str) {
        let made = pages(text, MOST_SHOWN);
        let lasts = self.lasts("looks_minutes");
        let mut made = made.into_iter();
        let first = made.next().unwrap_or_default();
        self.callback(cx, i, answer::MESSAGE, json!({"content": first, "flags": EPHEMERAL, "allowed_mentions": {"parse": []}}), lasts);
        let app = if i.application_id.is_empty() { self.facts.application.clone() } else { i.application_id.clone() };
        for page in made {
            let body = json!({"content": page, "flags": EPHEMERAL, "allowed_mentions": {"parse": []}});
            let call = Call::new(Method::Post, format!("webhooks/{app}/{}", i.token), Some(body)).without_token();
            self.put(cx, Queued::new(call, Priority::Answer, format!("interaction:{}", i.id), "the rest of a long answer", Then::Nothing));
        }
    }

    /// Private answers taken down when their time's up (Discord lets the bot within 15 minutes). Each kind lasts its
    /// own time, so one due is taken down whatever was answered before it (a look's 14 minutes never holds back a
    /// public answer's 10).
    pub(crate) fn tidy_answers(&mut self, cx: &Cx<'_>) {
        let app = self.facts.application.clone();
        let mut due = Vec::new();
        self.answers_to_tidy.retain(|(token, at)| {
            let now = cx.clock.mono >= *at;
            if now {
                due.push((token.clone(), *at));
            }
            !now
        });
        for (token, at) in due {
            // Its 15 minutes are over a minute after its time at the latest: after a pause (the computer asleep),
            // Discord won't take it, so it's left
            let late = at + Duration::from_secs(60);
            if app.is_empty() || cx.clock.mono > late {
                continue;
            }
            let call = Call::new(Method::Delete, format!("webhooks/{app}/{token}/messages/@original"), None).without_token();
            self.put(cx, Queued::new(call, Priority::Chat, "answers", "taking down a private answer", Then::Nothing).until(late));
        }
    }
}

/// One case of the ledger, as `/case` reads it: time, kind, player, by, by_member, source, reason, duration, dry run,
/// ok, server, evidence.
type CaseRow = (i64, String, Option<String>, String, Option<String>, String, String, Option<i64>, bool, bool, Option<i64>, Option<String>);

/// How long a claim code works.
pub const CLAIM_SECONDS: i64 = 15 * 60;
/// Wrong codes from one person before theirs stop counting.
pub const CLAIM_TRIES: i64 = 5;

/// Two codes compared in the same time whatever they hold.
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The choices offered, by what they stand for (kept small).
pub(crate) type Chosen = std::collections::VecDeque<(String, String)>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_commands_boxes_come_from_its_usage_line() {
        let names: Vec<&str> = boxes("<player> [time] [reason]").iter().map(|b| b.name).collect();
        assert_eq!(names, ["player", "time", "reason"]);
        assert!(boxes("<player> [time] [reason]")[0].required);
        assert_eq!(boxes("[time | gameover] [reason]").iter().map(|b| b.name).collect::<Vec<_>>(), ["time", "reason"]);
        assert_eq!(boxes("<number> [why]").iter().map(|b| b.name).collect::<Vec<_>>(), ["number", "reason"]);
        // A strike's list after its player is the list box offered as it's typed; a list first is only what follows
        assert_eq!(boxes("<player> <list | name> [note]").iter().map(|b| b.name).collect::<Vec<_>>(), ["player", "rule", "reason"]);
        assert_eq!(boxes("[list | word]").iter().map(|b| b.name).collect::<Vec<_>>(), ["words"]);
        // A mute's kind (P15), after its player; a shadow mute is /shadowmute's alone (decided 4 December 2026)
        let mute = vergil::command::find_spec("mute").unwrap().usage;
        assert_eq!(boxes_of("mute", mute).iter().map(|b| b.name).collect::<Vec<_>>(), ["player", "silence", "time", "reason"]);
        assert_eq!(boxes_of("shadowmute", "<player> [time] [reason]").iter().map(|b| b.name).collect::<Vec<_>>(), ["player", "silence", "time", "reason"]);
        assert_eq!(boxes(mute).iter().map(|b| b.name).collect::<Vec<_>>(), ["player", "time", "reason"], "in game: a player, a time, a reason");
    }

    #[test]
    fn pages_break_between_lines_and_a_long_line_between_words() {
        let words: Vec<String> = (0..1000).map(|n| format!("word{n}")).collect();
        let text = format!("head\n{}\nlast line", words.join(", "));
        let made = pages(&text, MOST_SHOWN);
        assert!(made.len() > 2 && made.iter().all(|p| p.chars().count() <= MOST_SHOWN), "{:?}", made.iter().map(|p| p.len()).collect::<Vec<_>>());
        assert_eq!(made[0], "head", "the long line starts a page of its own");
        assert!(made.last().unwrap().ends_with("last line"));
        let all = made.join(" ");
        let found: Vec<&str> = all.split([' ', ',', '\n']).filter(|w| w.starts_with("word")).collect();
        assert_eq!(found.len(), 1000, "no word broken or lost");
        assert_eq!(pages("short", MOST_SHOWN), ["short"]);
    }

    #[test]
    fn a_code_is_compared_whole() {
        assert!(same(b"ABCD2345", b"ABCD2345"));
        assert!(!same(b"ABCD2346", b"ABCD2345"));
        assert!(!same(b"", b""));
    }
}
