//! People asking staff for something: reports, appeals, and Contact the staff (the Python version's `reports.py`,
//! `appeals.py` and `contact.py`).
//!
//! - **Reports** (`!report` in game, `/report`, right-click "Report message"): one ticket for a player while it's
//!   open, however many report them; what they add goes on it. A reporter waits `reporter_cooldown_seconds` between
//!   reports and has at most `most_at_once` open; enough different people within `threshold_minutes` pings staff once.
//!   How often someone's reports get acted on shows beside their name. Reporters are told when staff act (by DM, in
//!   game, or as they next join); nobody else is ever told who reported whom.
//! - **Appeals** (`/appeal <name | ID | code>`): a ticket staff can lift, shorten (a ban becomes a timed kick) or
//!   deny (with a reason, and the wait before asking again); the outcome goes by DM; one open at a time. A code is
//!   only the player's to have read; **an appeal giving only a name can't lock the player out**, as anyone can type
//!   one.
//! - **Contact the staff**: a button in a channel opens a private thread with staff and a ticket; one person, one
//!   thread at a time, `cooldown_minutes` apart; quiet for `close_after_days`, it closes.

use serde_json::{Value, json};
use vergil::Rank;

use crate::bot::{Asked, Bot, Cx, Then};
use crate::card::{Card, Owner};
use crate::clean::{clean, clean_for, tagged};
use crate::model::Interaction;
use crate::moderation::{pick_box, text_box};
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::store::{self, State};
use crate::texts::{heading, say};

/// The case an appeal is about: case, kind, duration, by, by_member, reason, time, server.
type AppealedCase = (i64, String, Option<i64>, String, Option<String>, String, i64, Option<i64>);

/// A reason's room.
const WHY_ROOM: usize = 500;
/// What counts as staff agreeing with a report.
const UPHOLDS: [&str; 4] = ["mute", "ban", "warn", "kick"];
/// A denied appeal's "no more appeals on this".
const NEVER: i64 = -1;
/// Questions a form holds.
const MOST_QUESTIONS: usize = 5;
/// How long an appeal's form is taken as coming with the player's code, once /appeal was given it: kept here, never
/// read from the form (audit 2026-12-07, C16).
const PROVED_FOR: i64 = 3600;

/// The cooldown that says this member gave this player's code to /appeal.
fn proved_key(member: &str, player: &str) -> String {
    format!("appealcode:{member}:{player}")
}

/// What became of a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reported {
    /// Taken: a ticket.
    Taken,
    /// They reported someone a moment ago.
    TooSoon,
    /// They have enough open already.
    TooMany,
    /// They've reported this player already (what they said is added).
    Already,
    /// It reaches nobody.
    Off,
}

impl Bot {
    // ---- reports -----------------------------------------------------------------------------------------------

    fn takes_reports(&self, from: &str) -> bool {
        self.settings.on("reports.enabled") && self.settings.mode() == "bot" && self.settings.list("reports.from").iter().any(|f| f == from)
    }

    fn track_record(&self, cx: &Cx<'_>, reporter: &str) -> String {
        let (made, upheld): (i64, i64) = cx.db.query_row("SELECT COUNT(*), COALESCE(SUM(upheld), 0) FROM reports WHERE reporter = ?1", [reporter], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or((0, 0));
        if made == 0 {
            return say(&self.settings, "reports.first", &[]);
        }
        say(&self.settings, "reports.record", &[("made", &format!("{made} report{}", if made == 1 { "" } else { "s" })), ("upheld", &upheld.to_string())])
    }

    /// A report of a player: what became of it, and its ticket.
    #[allow(clippy::too_many_arguments)] // who reported whom, and why
    pub(crate) fn report(&mut self, cx: &Cx<'_>, reporter: &str, reporter_name: &str, player: &str, player_name: &str, why: &str, from: &str) -> (Reported, Option<i64>) {
        let player = player.to_lowercase();
        let why: String = why.chars().take(WHY_ROOM).collect();
        if !self.takes_reports(from) {
            return (Reported::Off, None);
        }
        let problem = format!("report:{player}");
        if let Ok(Some(ongoing)) = store::ongoing(cx.db, &problem)
            && cx.db.query_row("SELECT 1 FROM reports WHERE ticket = ?1 AND reporter = ?2", db::rusqlite::params![ongoing, reporter], |_| Ok(())).is_ok()
        {
            if !why.is_empty() {
                let line = say(&self.settings, "reports.added", &[("who", &self.reporter_shown(cx, reporter, reporter_name)), ("why", &clean(&why))]);
                self.add_line(cx, ongoing, &line, false);
                self.show(cx, ongoing);
            }
            return (Reported::Already, Some(ongoing));
        }
        let wait = self.settings.number("reports.reporter_cooldown_seconds") as i64;
        let last: Option<i64> = cx.db.query_row("SELECT MAX(time) FROM reports WHERE reporter = ?1", [reporter], |r| r.get(0)).ok().flatten();
        if wait > 0 && last.is_some_and(|at| cx.clock.wall - at < wait) {
            return (Reported::TooSoon, None);
        }
        let most = self.settings.number("reports.most_at_once") as i64;
        let open: i64 = cx
            .db
            .query_row("SELECT COUNT(DISTINCT r.ticket) FROM reports r JOIN tickets t ON t.id = r.ticket WHERE r.reporter = ?1 AND t.state IN ('open', 'active')", [reporter], |r| r.get(0))
            .unwrap_or(0);
        if most > 0 && open >= most {
            return (Reported::TooMany, None);
        }
        let on = self.on_now(&player).first().map(|(s, _, _)| *s);
        let server_name = on.map(|s| self.server_name(cx, s)).unwrap_or_default();
        let record = self.track_record(cx, reporter);
        let line = say(&self.settings, "reports.made", &[
            ("reporter", &format!("{}{}", self.reporter_bold(cx, reporter, reporter_name), mention(reporter))),
            ("record", &record),
            ("player", tagged(player_name, &player, &server_name, "", true).as_str()),
            ("why", &if why.is_empty() { String::new() } else { format!(": {}", clean(&why)) }),
        ]);
        let mut card = Card::new("reports-made", line, heading(&self.settings, "citizens", "A report"), lore::Part::Vergil).about(&player, player_name);
        if let Some(s) = on {
            card = card.on(s, &server_name);
        }
        let said = self.said_before(cx, &player, self.settings.number("reports.evidence_lines") as usize, cx.clock.wall);
        if !said.is_empty() {
            card.fields.push((say(&self.settings, "moderation.said", &[]), crate::clean::cut(&said.join("\n"), crate::card::MOST_FIELD)));
        }
        card.owner = Owner::People;
        card.problem = problem;
        let Some(number) = self.open_as(cx, card, "reports") else { return (Reported::Off, None) };
        let player_key = store::player_key(cx.db, &player, player_name, cx.clock.wall);
        let _ = cx.db.execute(
            "INSERT INTO reports (time, reporter, reporter_name, player, why, source, ticket, upheld) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            db::rusqlite::params![cx.clock.wall, reporter, reporter_name, player_key, why, from, number],
        );
        self.enough_people(cx, &player, player_name, number);
        let reporter_said = if vergil::tag::is_player_id(reporter) { self.label(cx, reporter, reporter_name) } else { reporter_name.to_owned() };
        let text = format!("{reporter_said} reported {}{}", self.label(cx, &player, player_name), if why.is_empty() { ".".to_owned() } else { format!(": {why}") });
        self.tell_staff(cx, &lore::callout("request", &text).unwrap_or(text.clone()), reporter);
        (Reported::Taken, Some(number))
    }

    /// Whoever reported, as a card's line names them: a player by their tag with only their name in bold (as the
    /// player they reported is), anyone else by their name in bold.
    fn reporter_bold(&self, cx: &Cx<'_>, reporter: &str, name: &str) -> String {
        if vergil::tag::is_player_id(reporter) {
            return self.tag(cx, reporter, name, true).0;
        }
        format!("**{}**", self.reporter_shown(cx, reporter, name))
    }

    fn reporter_shown(&self, cx: &Cx<'_>, reporter: &str, name: &str) -> String {
        if let Some(member) = reporter.strip_prefix("discord:") {
            return self.actor(cx, name, Some(member)).0;
        }
        if vergil::tag::is_player_id(reporter) {
            return self.tag(cx, reporter, name, false).0;
        }
        clean(name)
    }

    /// A kind of card that isn't a feed's: its line says where, and whether at all.
    pub(crate) fn open_as(&mut self, cx: &Cx<'_>, card: Card, usual: &str) -> Option<i64> {
        let line = self.settings.kind(&card.kind);
        if !line.post {
            return None;
        }
        let channel = if line.channel.is_empty() { usual.to_owned() } else { line.channel };
        self.open(cx, card, &channel, false)
    }

    /// Enough different people at once is worth a ping: once, as it gets there.
    fn enough_people(&mut self, cx: &Cx<'_>, player: &str, name: &str, number: i64) {
        let needed = self.settings.number("reports.threshold") as i64;
        let line = self.settings.kind("reports-many");
        if needed <= 0 || !line.post {
            return;
        }
        let minutes = self.settings.number("reports.threshold_minutes").max(1.0);
        let since = cx.clock.wall - (minutes * 60.0) as i64;
        let people: i64 = cx
            .db
            .query_row("SELECT COUNT(DISTINCT r.reporter) FROM reports r JOIN players p ON p.id = r.player WHERE p.player_id = ?1 AND r.time >= ?2", db::rusqlite::params![player, since], |r| r.get(0))
            .unwrap_or(0);
        if people != needed {
            return;
        }
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        let Some(places) = ticket.places else { return };
        let who = self.tag(cx, player, name, true);
        let minutes_text = format!("{minutes}");
        let on_card = say(&self.settings, "reports.many", &[("people", &people.to_string()), ("player", who.as_str()), ("minutes", &minutes_text), ("ticket", "")]);
        self.add_line(cx, number, on_card.trim_end_matches([':', ' ']), false);
        self.show(cx, number);
        if places.message.is_empty() {
            return;
        }
        let link = format!("[{}]({})", say(&self.settings, "ticket.number", &[("number", &number.to_string())]), self.link(&places));
        let text = say(&self.settings, "reports.many", &[("people", &people.to_string()), ("player", who.as_str()), ("minutes", &minutes_text), ("ticket", &link)]);
        let mention = self.mentions(&line.ping);
        let body = json!({"content": crate::clean::cut(&format!("{mention}{text}"), 1990), "allowed_mentions": self.allowed(&line.ping)});
        let call = Call::new(Method::Post, format!("channels/{}/messages", places.channel), Some(body));
        let then = Then::Line { channel: places.channel.clone(), remove_after: line.remove_after };
        self.put(cx, Queued::new(call, Priority::Alert, format!("channel:{}", places.channel), "enough reports to ping about", then).tagged(format!("channel:{}", places.channel)));
    }

    /// Someone acted on a report's ticket: everyone's report on it goes down as right, and they're told, once.
    pub(crate) fn upheld(&mut self, cx: &Cx<'_>, number: i64) {
        let waiting = self.reporters(cx, number);
        let _ = cx.db.execute("UPDATE reports SET upheld = 1 WHERE ticket = ?1", [number]);
        if matches!(self.settings.text("reports.tell_reporter").as_str(), "acted" | "all") {
            self.tell_reporters(cx, waiting, "reports.told_acted");
        }
    }

    /// Nothing came of it: they hear only if `tell_reporter` is `all`.
    pub(crate) fn dismissed(&mut self, cx: &Cx<'_>, number: i64) {
        if self.settings.text("reports.tell_reporter") == "all" {
            let waiting = self.reporters(cx, number);
            self.tell_reporters(cx, waiting, "reports.told_dismissed");
        }
    }

    fn reporters(&self, cx: &Cx<'_>, number: i64) -> Vec<(String, String)> {
        cx.db
            .prepare("SELECT r.reporter, COALESCE(p.player_id, '') FROM reports r LEFT JOIN players p ON p.id = r.player WHERE r.ticket = ?1 AND r.upheld = 0")
            .and_then(|mut s| s.query_map([number], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default()
    }

    /// Whoever reported, however they did: by DM from Discord (which they may have closed), on a server now, or as
    /// they next join.
    fn tell_reporters(&mut self, cx: &Cx<'_>, rows: Vec<(String, String)>, key: &str) {
        for (reporter, player) in rows {
            if let Some(member) = reporter.strip_prefix("discord:") {
                let text = say(&self.settings, key, &[("player", self.tag(cx, &player, "", false).as_str())]);
                self.dm(cx, member, json!({"content": text, "allowed_mentions": {"parse": []}}), "telling someone how their report went", None);
                continue;
            }
            let text = say(&self.settings, key, &[("player", &self.label(cx, &player, ""))]);
            let text = lore::callout("request", &text).unwrap_or(text);
            match self.on_now(&reporter).first() {
                Some((server, _, _)) => self.out.push(crate::bot::Effect::Tell { server: *server, player: reporter.clone(), text }),
                None => {
                    if let Some(key) = store::player_key(cx.db, &reporter, "", cx.clock.wall) {
                        let _ = vergil::Book::new(cx.db).add_notice(key, &text, cx.clock.wall);
                    }
                }
            }
        }
    }

    /// A moderator dealt with a reported player some other way (in game, say): on the report's card, which counts as
    /// acted on, and it's still theirs to close. Whether there was one. An event rule's act is never staff dealing
    /// with them: it upholds no report, and isn't taken for their latest act.
    pub(crate) fn report_case(&mut self, cx: &Cx<'_>, player: &str, pressed: Option<i64>) -> bool {
        if player.is_empty() {
            return false;
        }
        let Ok(Some(number)) = store::ongoing(cx.db, &format!("report:{player}")) else { return false };
        if Some(number) == pressed {
            return false;
        }
        let last: Option<(String, Option<i64>, String, bool, String)> = cx
            .db
            .query_row(
                "SELECT a.kind, a.duration, a.by_name, a.ok, a.source FROM actions a JOIN players p ON p.id = a.player WHERE p.player_id = ?1 AND a.source <> 'rule'
                 ORDER BY a.id DESC LIMIT 1",
                [player],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get(4)?)),
            )
            .ok();
        let Some((kind, duration, by, ok, source)) = last else { return false };
        if !UPHOLDS.contains(&kind.as_str()) || !ok || source == "vote" {
            return false; // a vote isn't staff agreeing
        }
        let shown = if kind == "ban" && duration.is_some() { "kicked" } else { crate::serverfeed::verb(&kind) };
        self.add_line(cx, number, &format!("{} {shown} them", clean(&by)), true);
        self.upheld(cx, number);
        self.touched(cx, number);
        self.show(cx, number);
        true
    }

    /// `!report` in game.
    pub(crate) fn report_in_game(&mut self, cx: &Cx<'_>, ask: &vergil::BotAsk) -> String {
        let (typed, why) = split_player(&ask.rest);
        let Some((player, name)) = self.find_one(cx, &typed).or_else(|| self.on_one_server(ask.server, &typed)) else {
            return format!("Nobody called {typed} has been seen: their name in full, their #number, or the start of their player ID.");
        };
        if player == ask.id {
            return "You can't report yourself.".to_owned();
        }
        match self.report(cx, &ask.id, &ask.name, &player, &name, &why, "game") {
            (Reported::TooMany, _) => say(&self.settings, "reports.too_many", &[]),
            (Reported::TooSoon, _) => format!("You reported someone a moment ago. Give it {}.", vergil::time::describe_time(self.settings.number("reports.reporter_cooldown_seconds").max(1.0) as u64)),
            (Reported::Already, _) => if why.is_empty() { format!("You've reported {} already: the staff have it.", self.label(cx, &player, &name)) } else { "Added to your report.".to_owned() },
            (Reported::Off, _) => "That can't reach anyone just now.".to_owned(),
            (Reported::Taken, _) if self.settings.get("reports.thank_reporter").as_bool().unwrap_or(true) => {
                lore::callout("request", &format!("Thanks: the staff have your report of {} on Discord.", self.label(cx, &player, &name))).unwrap_or_default()
            }
            (Reported::Taken, _) => "Sent.".to_owned(),
        }
    }

    /// Someone on a server by their #number there, or a name as they're on it now.
    fn on_one_server(&self, server: i64, typed: &str) -> Option<(String, String)> {
        let s = self.servers.get(&server)?;
        if let Some(number) = typed.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
            return s.players.iter().find(|p| p.number == number).map(|p| (p.id.clone(), p.name.clone()));
        }
        let matching: Vec<_> = s.players.iter().filter(|p| p.name.eq_ignore_ascii_case(typed)).collect();
        (matching.len() == 1).then(|| (matching[0].id.clone(), matching[0].name.clone()))
    }

    /// `/report` and right-click "Report message".
    pub(crate) fn report_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let who = i.who();
        let reporter = format!("discord:{}", who.id());
        if i.name() == "Report message" {
            if !self.takes_reports("discord") {
                self.answer(cx, i, &say(&self.settings, "reports.off", &[]), None);
                return;
            }
            let Some(message) = i.target_message() else {
                self.answer(cx, i, "That message can't be read.", None);
                return;
            };
            let id = format!("huragok:reportmsg:{}:{}", message.channel_id, message.id);
            // Who wrote it and what it said come with the right-click alone: kept until the form's sent
            let author = message.author.clone().unwrap_or_default();
            let author_name = author.global_name.clone().filter(|n| !n.is_empty()).unwrap_or(author.username.clone());
            let now = cx.clock.mono;
            self.quoted.retain(|_, (_, _, _, at)| now.duration_since(*at) < std::time::Duration::from_secs(3600));
            self.quoted.insert((who.id(), id.clone()), (author.id, author_name, message.content.clone(), now));
            let title = say(&self.settings, "reports.form_title", &[]);
            self.form(cx, i, &id, &title, vec![text_box("why", &say(&self.settings, "reports.form_why", &[]), "", false, true, "")]);
            return;
        }
        let typed = self.meant(&i.option("player"));
        let why = i.option("why");
        let Some((player, name)) = self.find_one(cx, &typed) else {
            // A name two players share is never guessed between
            let key = if self.find_some(cx, &typed).len() > 1 { "reports.several" } else { "reports.no_such_player" };
            let text = say(&self.settings, key, &[("player", &clean_for(&typed, false))]);
            self.answer(cx, i, &text, None);
            return;
        };
        let (reported, ticket) = self.report(cx, &reporter, &who.shown(), &player, &name, &why, "discord");
        // Sent second is still the only evidence of a voice there can be: kept on the card it's added to
        if matches!(reported, Reported::Taken | Reported::Already)
            && let Some(ticket) = ticket
            && let Some(file) = i.attachment("proof")
        {
            self.keep_proof(cx, ticket, &who.shown(), file);
        }
        let added = matches!(reported, Reported::Already) && i.attachment("proof").is_some();
        let answer = match (reported, ticket) {
            (Reported::Taken, _) => say(&self.settings, "reports.thanks", &[("of", &format!(" of {}", self.tag(cx, &player, &name, false)))]),
            (Reported::Already, _) if why.is_empty() && !added => say(&self.settings, "reports.already", &[("player", self.tag(cx, &player, &name, false).as_str())]),
            (Reported::Already, _) => say(&self.settings, "reports.added_answer", &[]),
            (Reported::TooSoon, _) => {
                let last: i64 = cx.db.query_row("SELECT MAX(time) FROM reports WHERE reporter = ?1", [&reporter], |r| r.get(0)).unwrap_or(cx.clock.wall);
                let when = last + self.settings.number("reports.reporter_cooldown_seconds") as i64;
                say(&self.settings, "reports.too_soon", &[("when", &format!("<t:{when}:R>"))])
            }
            (Reported::TooMany, _) => say(&self.settings, "reports.too_many", &[]),
            (Reported::Off, _) => say(&self.settings, "reports.off", &[]),
        };
        self.done_answer(cx, i, &answer);
    }

    /// A file sent with a report. A picture or a clip that fits is posted where the card will end up, for good (what's
    /// sent with a command is only there for a while, and cards move), and the card links to it; anything else, or
    /// too big, isn't read or posted under the bot's name (anyone can run /report): only pointed at.
    fn keep_proof(&mut self, cx: &Cx<'_>, ticket: i64, who: &str, file: (String, u64, String, String)) {
        let (name, size, kind, url) = file;
        let picture_or_clip = kind.starts_with("image/") || kind.starts_with("video/");
        if !picture_or_clip || size > self.upload_limit() as u64 || !crate::rest::is_discords_file(&url) {
            self.proof_pointed_at(cx, ticket, who, &name, &url);
            return;
        }
        let then = Then::ProofFetched { ticket, who: who.to_owned(), name, url: url.clone() };
        self.put(cx, Queued::new(Call::fetch(&url), Priority::Moderation, "files", "downloading what came with a report", then));
    }

    /// The file downloaded: posted where the card will end up.
    pub(crate) fn fetched(&mut self, cx: &Cx<'_>, then: Then, bytes: Vec<u8>) {
        let Then::ProofFetched { ticket, who, name, url } = then else { return };
        let channel = self.keeps_in(cx, ticket);
        if channel.is_empty() {
            self.proof_pointed_at(cx, ticket, &who, &name, &url);
            return;
        }
        let number = say(&self.settings, "ticket.number", &[("number", &ticket.to_string())]);
        let mut body = json!({"content": say(&self.settings, "reports.proof", &[("ticket", &number), ("who", &clean(&who))]), "allowed_mentions": {"parse": []}});
        let files = self.attach(&mut body, vec![crate::rest::File::new(&name, bytes)]);
        if files.is_empty() {
            self.proof_pointed_at(cx, ticket, &who, &name, &url);
            return;
        }
        let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body)).with_files(files);
        let then = Then::ProofKept { ticket, who, name, url, channel: channel.clone() };
        self.put(cx, Queued::new(call, Priority::Moderation, format!("channel:{channel}"), "keeping what came with a report", then));
    }

    /// The file kept: the card links to it.
    pub(crate) fn proof_kept(&mut self, cx: &Cx<'_>, ticket: i64, who: &str, name: &str, link: &str) {
        let line = say(&self.settings, "reports.proof_line", &[("who", &clean(who)), ("name", &clean(name)), ("link", link)]);
        self.add_line(cx, ticket, &line, true);
        self.show(cx, ticket);
    }

    /// The file only pointed at, while Discord keeps it.
    pub(crate) fn proof_pointed_at(&mut self, cx: &Cx<'_>, ticket: i64, who: &str, name: &str, url: &str) {
        let line = say(&self.settings, "reports.proof_link", &[("who", &clean(who)), ("name", &clean(name)), ("link", url)]);
        self.add_line(cx, ticket, &line, true);
        self.show(cx, ticket);
    }

    /// A message reported: one ticket for it, however many report it.
    pub(crate) fn message_report_sent(&mut self, cx: &Cx<'_>, i: &Interaction, channel: &str, message: &str) {
        let who = i.who();
        let reporter = format!("discord:{}", who.id());
        let why: String = i.field("why").chars().take(WHY_ROOM).collect();
        let link = format!("https://discord.com/channels/{}/{channel}/{message}", self.settings.guild());
        let problem = format!("message:{link}");
        if let Ok(Some(ongoing)) = store::ongoing(cx.db, &problem)
            && cx.db.query_row("SELECT 1 FROM reports WHERE ticket = ?1 AND reporter = ?2", db::rusqlite::params![ongoing, reporter], |_| Ok(())).is_ok()
        {
            self.done_answer(cx, i, "You've reported that already: the staff have it.");
            return;
        }
        let channel_name = self.facts.find_channel(channel).and_then(|c| c.name.clone()).unwrap_or_default();
        // Who wrote it and what it said, as the right-click brought them (lost only if Huragok restarted between)
        let (author_id, author_name, quoted) = self
            .quoted
            .remove(&(who.id(), format!("huragok:reportmsg:{channel}:{message}")))
            .map(|(id, name, said, _)| (id, name, said))
            .unwrap_or_default();
        let author = if author_name.is_empty() { "**someone**".to_owned() } else { format!("**{}**{}", clean(&author_name), mention(&format!("discord:{author_id}"))) };
        let line = say(&self.settings, "reports.message", &[
            ("reporter", &format!("{}{}", self.reporter_bold(cx, &reporter, &who.shown()), mention(&reporter))),
            ("record", &self.track_record(cx, &reporter)),
            ("author", &author),
            ("channel", &format!("#{}", clean(&channel_name))),
            ("link", &link),
            ("why", &if why.is_empty() { String::new() } else { format!(": {}", clean(&why)) }),
        ]);
        let mut card = Card::new("reports-message", line, heading(&self.settings, "citizens", "A report"), lore::Part::Vergil);
        if !author_name.is_empty() {
            let said = if quoted.trim().is_empty() { say(&self.settings, "reports.no_text", &[]) } else { crate::clean::cut(&clean(&quoted), crate::card::MOST_FIELD) };
            card.fields.push((say(&self.settings, "reports.the_message", &[]), said));
        }
        card.owner = Owner::People;
        card.problem = problem;
        let Some(number) = self.open_as(cx, card, "reports") else {
            self.done_answer(cx, i, &say(&self.settings, "reports.off", &[]));
            return;
        };
        let _ = cx.db.execute(
            "INSERT INTO reports (time, reporter, reporter_name, player, why, source, ticket, upheld) VALUES (?1, ?2, ?3, NULL, ?4, 'message', ?5, 0)",
            db::rusqlite::params![cx.clock.wall, reporter, who.shown(), why, number],
        );
        self.done_answer(cx, i, &say(&self.settings, "reports.thanks", &[("of", "")]));
    }

    // ---- appeals ----------------------------------------------------------------------------------------------

    /// What's against them that can be appealed here, the heaviest first ("" for nothing).
    fn what_stands(&self, cx: &Cx<'_>, player: &str) -> String {
        let now = self.standing(cx, player);
        let allowed = self.settings.list("appeals.for");
        [("ban", now.banned), ("kick", now.kicked), ("mute", now.muted)].iter().find(|(kind, on)| *on && allowed.iter().any(|a| a == kind)).map_or_else(String::new, |(k, _)| (*k).to_owned())
    }

    /// Their code, made the first time it's asked for: six random hex digits, kept for good, the same for that player.
    pub fn appeal_code(&self, cx: &Cx<'_>, player: &str) -> Option<String> {
        let key = store::player_key(cx.db, player, "", cx.clock.wall)?;
        // Vergil's book makes it: a ban's message carries the same code (appeals.in_reason)
        vergil::Book::new(cx.db).appeal_code(key, player, cx.clock.wall).ok()
    }

    /// Everyone it could be: a code or a whole ID is one player; the start of an ID, or a name (now or before), can be
    /// several. Which of several is never guessed. (player, name, proved by a code)
    fn appealing_for(&self, cx: &Cx<'_>, typed: &str) -> Vec<(String, String, bool)> {
        let typed = typed.trim();
        if typed.len() == 6 && typed.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok((player, name)) = cx.db.query_row(
                "SELECT p.player_id, p.name FROM appeal_codes c JOIN players p ON p.id = c.player WHERE c.code = ?1",
                [typed.to_uppercase()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
        {
            return vec![(player, name, true)];
        }
        let lower = typed.to_lowercase();
        let rows: Vec<(String, String)> = if vergil::tag::is_player_id(&lower) || vergil::tag::is_id_start(&lower) {
            cx.db
                .prepare("SELECT player_id, name FROM players WHERE player_id LIKE ?1 LIMIT 5")
                .and_then(|mut s| s.query_map([format!("{lower}%")], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default()
        } else {
            cx.db
                .prepare("SELECT DISTINCT p.player_id, p.name FROM player_names n JOIN players p ON p.id = n.player WHERE n.folded = ?1 LIMIT 5")
                .and_then(|mut s| s.query_map([vergil::text::plain_name(typed)], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default()
        };
        rows.into_iter().map(|(p, n)| (p, n, false)).collect()
    }

    /// When they can appeal this again (`None`: now; `Some(NEVER)`: no more). What it waits on is whoever appealed,
    /// for that player; only what came with the code counts against the player, as only they have it: a stranger's
    /// appeal with only a name can't lock them out. Something new against them starts it over: never an event rule's
    /// act, which nothing in moderation acts on (nothing of it is in force to appeal).
    fn next_allowed(&self, cx: &Cx<'_>, member: &str, player: &str, about: &str) -> Option<i64> {
        let key = vergil::Book::new(cx.db).player(player).ok().flatten()?.key;
        let last: Option<(Option<i64>, i64)> = cx
            .db
            .query_row(
                "SELECT again, COALESCE(decided, time) FROM appeals WHERE player = ?1 AND (member = ?2 OR proved = 1) AND COALESCE(outcome, '') NOT IN ('', 'closed')
                 AND (?3 = '' OR about = ?3) ORDER BY COALESCE(decided, time) DESC, id DESC LIMIT 1",
                db::rusqlite::params![key, member, about],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let (again, at) = last?;
        let newest: Option<i64> = cx
            .db
            .query_row("SELECT MAX(time) FROM actions WHERE player = ?1 AND kind IN ('ban', 'kick', 'mute') AND ok = 1 AND dry_run = 0 AND source <> 'rule'", [key], |r| r.get(0))
            .ok()
            .flatten();
        if newest.is_some_and(|n| n > at) {
            return None;
        }
        match again {
            Some(NEVER) => Some(NEVER),
            Some(when) => (when > cx.clock.wall).then_some(when),
            None => {
                let days = self.settings.number("appeals.cooldown_days");
                let when = at + (days * 86_400.0) as i64;
                (days > 0.0 && when > cx.clock.wall).then_some(when)
            }
        }
    }

    /// `/appeal <name | ID | code>`: the form, once it's known there's something to appeal and nothing waiting.
    pub(crate) fn appeal_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.settings.on("appeals.enabled") {
            self.answer(cx, i, &say(&self.settings, "appeals.off", &[]), None);
            return;
        }
        let typed = i.option("who");
        let found = self.appealing_for(cx, &typed);
        let with_something: Vec<(String, String, bool)> = found.iter().filter(|(p, _, _)| !self.what_stands(cx, p).is_empty()).cloned().collect();
        let (player, name, proved) = match with_something.len() {
            0 => {
                // Something stands that isn't taken here: that's said, rather than "nothing"
                let other = found.first().map(|(p, _, _)| self.standing(cx, p)).and_then(|now| [("ban", now.banned), ("kick", now.kicked), ("mute", now.muted)].into_iter().find(|(_, on)| *on).map(|(k, _)| k));
                let text = match other {
                    Some(kind) => say(&self.settings, "appeals.not_here", &[("what", &say(&self.settings, &format!("appeals.about_{kind}"), &[]))]),
                    None => say(&self.settings, "appeals.nothing", &[("who", &clean_for(&typed, false))]),
                };
                self.answer(cx, i, &text, None);
                return;
            }
            1 => with_something[0].clone(),
            _ => {
                let players = with_something.iter().map(|(p, n, _)| crate::clean::label(n, p, "", "")).collect::<Vec<_>>().join(", ");
                let text = say(&self.settings, "appeals.which", &[("who", &clean_for(&typed, false)), ("players", &players)]);
                self.answer(cx, i, &text, None);
                return;
            }
        };
        if self.settings.on("appeals.code_only") && !proved {
            self.answer(cx, i, &say(&self.settings, "appeals.code_needed", &[]), None);
            return;
        }
        let about = self.what_stands(cx, &player);
        let member = i.who().id();
        // One waiting already: theirs to wait on, unless this comes with the code, which joins it (it's the player's)
        if let Ok(Some(open)) = store::ongoing(cx.db, &format!("appeal:{player}"))
            && self.appeal_undecided(cx, open)
            && !proved
        {
            let opened: i64 = store::ticket(cx.db, open).ok().flatten().map_or(cx.clock.wall, |t| t.opened);
            let text = say(&self.settings, "appeals.already", &[("player", self.tag(cx, &player, &name, false).as_str()), ("when", &format!("<t:{opened}:R>"))]);
            self.answer(cx, i, &text, None);
            return;
        }
        match self.next_allowed(cx, &member, &player, &about) {
            Some(NEVER) => {
                self.answer(cx, i, &say(&self.settings, "appeals.no_more", &[]), None);
                return;
            }
            Some(when) => {
                let text = say(&self.settings, "appeals.too_soon", &[("when", &format!("<t:{when}:R>"))]);
                self.answer(cx, i, &text, None);
                return;
            }
            None => {}
        }
        let mut questions: Vec<String> = self.settings.list("appeals.questions").into_iter().take(MOST_QUESTIONS).collect();
        if questions.is_empty() {
            questions = vec!["What happened?".into(), "Why should it be lifted?".into()];
        }
        let boxes: Vec<Value> = questions.iter().enumerate().map(|(n, q)| text_box(&format!("q{n}"), q, "", n == 0, true, "")).collect();
        let title = say(&self.settings, "appeals.form_title", &[]);
        if proved {
            let _ = store::set_cooldown(cx.db, &proved_key(&member, &player), Some(cx.clock.wall + PROVED_FOR));
        }
        self.form(cx, i, &format!("huragok:appeal:{player}:{about}:{}", u8::from(proved)), &title, boxes);
    }

    /// An appeal's form sent: its ticket. Checked again as /appeal checked it, as a form's own words (its player, what's
    /// appealed, "with the code") are what one made up by hand would say, and things change while it's written: what
    /// stands is read now, and the code counts only if this member gave it to /appeal (audit 2026-12-07, C16).
    pub(crate) fn appeal_sent(&mut self, cx: &Cx<'_>, i: &Interaction, player: &str, proved: bool) {
        let who = i.who();
        let member = who.id();
        if !self.settings.on("appeals.enabled") {
            self.answer(cx, i, &say(&self.settings, "appeals.off", &[]), None);
            return;
        }
        let proved = proved && store::cooldown(cx.db, &proved_key(&member, player), cx.clock.wall).ok().flatten().is_some();
        let about = self.what_stands(cx, player);
        if about.is_empty() {
            let name = self.name_of(cx, player, "");
            self.answer(cx, i, &say(&self.settings, "appeals.nothing", &[("who", &clean_for(&name, false))]), None);
            return;
        }
        if self.settings.on("appeals.code_only") && !proved {
            self.answer(cx, i, &say(&self.settings, "appeals.code_needed", &[]), None);
            return;
        }
        match self.next_allowed(cx, &member, player, &about) {
            Some(NEVER) => {
                self.answer(cx, i, &say(&self.settings, "appeals.no_more", &[]), None);
                return;
            }
            Some(when) => {
                self.answer(cx, i, &say(&self.settings, "appeals.too_soon", &[("when", &format!("<t:{when}:R>"))]), None);
                return;
            }
            None => {}
        }
        let _ = store::set_cooldown(cx.db, &proved_key(&member, player), None);
        let about = about.as_str();
        let mut questions: Vec<String> = self.settings.list("appeals.questions").into_iter().take(MOST_QUESTIONS).collect();
        if questions.is_empty() {
            questions = vec!["What happened?".into(), "Why should it be lifted?".into()];
        }
        let answers: Vec<(String, String)> = questions.iter().enumerate().map(|(n, q)| (q.clone(), i.field(&format!("q{n}")))).filter(|(_, a)| !a.trim().is_empty()).collect();
        let name = self.name_of(cx, player, "");
        let problem = format!("appeal:{player}");
        let key = store::player_key(cx.db, player, &name, cx.clock.wall);
        if let Ok(Some(open)) = store::ongoing(cx.db, &problem) {
            if self.appeal_undecided(cx, open) && !proved {
                // Someone got there while this was being written: theirs is the one the staff answer
                let opened: i64 = store::ticket(cx.db, open).ok().flatten().map_or(cx.clock.wall, |t| t.opened);
                let text = say(&self.settings, "appeals.already", &[("player", self.tag(cx, player, &name, false).as_str()), ("when", &format!("<t:{opened}:R>"))]);
                self.answer(cx, i, &text, None);
                return;
            }
            if self.appeal_undecided(cx, open) {
                // One with only a name is joined by someone with the code: it's theirs now
                let line = format!("{} appeals this too{}", clean(&who.shown()), if proved { ", with their code" } else { "" });
                self.add_line(cx, open, &line, true);
                for (q, a) in &answers {
                    self.add_line(cx, open, &crate::clean::cut(&format!("**{}** {}", clean(q), clean(a)), 290), false);
                }
                let _ = cx.db.execute(
                    "INSERT INTO appeals (time, member, member_name, player, about, ticket, proved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    db::rusqlite::params![cx.clock.wall, member, who.shown(), key, about, open, i64::from(proved)],
                );
                self.show(cx, open);
                self.done_answer(cx, i, &format!("{} {}", say(&self.settings, "appeals.sent", &[]), say(&self.settings, "appeals.will_hear", &[])));
                return;
            }
            let _ = store::set_problem(cx.db, open, ""); // decided, and brought back: an ordinary card by now
        }
        // The case appealed: their latest ban or mute, never an event rule's (nothing of it is in force to appeal)
        let case: Option<AppealedCase> = key.and_then(|key| {
            cx.db
                .query_row(
                    "SELECT id, kind, duration, by_name, by_member, reason, time, server FROM actions WHERE player = ?1 AND kind IN ('ban', 'mute') AND ok = 1 AND dry_run = 0
                     AND source <> 'rule' ORDER BY id DESC LIMIT 1",
                    [key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
                )
                .ok()
        });
        let on = self.on_now(player).first().map(|(s, _, _)| self.server_name(cx, *s)).unwrap_or_default();
        let mut line = say(&self.settings, "appeals.made", &[
            ("member", &format!("**{}** (<@{member}>)", clean(&who.shown()))),
            ("what", &say(&self.settings, &format!("appeals.about_{about}"), &[])),
            ("player", tagged(&name, player, &on, "", true).as_str()),
        ]);
        if self.settings.text("appeals.in_reason").contains("{code}") {
            line.push(' ');
            line.push_str(&say(&self.settings, if proved { "appeals.with_code" } else { "appeals.name_only" }, &[]));
        }
        let mut card = Card::new("appeals-made", line, heading(&self.settings, "citizens", "An appeal"), lore::Part::Vergil).about(player, &name);
        for (q, a) in &answers {
            card.fields.push((crate::clean::cut(q, 250), crate::clean::cut(&clean(a), crate::card::MOST_FIELD)));
        }
        if let Some((id, kind, duration, by, by_member, reason, time, server)) = case {
            let what = if kind == "ban" && duration.is_some() { "kick" } else { kind.as_str() };
            let reason = vergil::action::plain_kick_reason(&reason);
            let text = say(&self.settings, "appeals.case", &[
                ("number", &id.to_string()),
                ("what", what),
                ("by", self.actor(cx, &by, by_member.as_deref()).as_str()),
                ("when", &format!("<t:{time}:R>")),
                ("why", &if reason.is_empty() { String::new() } else { format!(": {}", clean(&reason)) }),
            ]);
            card.fields.push((say(&self.settings, "appeals.the_case", &[]), text));
            if let Some(s) = server {
                let n = self.server_name(cx, s);
                card = card.on(s, &n);
            }
        }
        card.owner = Owner::People;
        card.problem = problem;
        let Some(number) = self.open_as(cx, card, "appeals") else {
            self.done_answer(cx, i, &say(&self.settings, "appeals.nowhere", &[]));
            return;
        };
        let _ = cx.db.execute(
            "INSERT INTO appeals (time, member, member_name, player, about, ticket, proved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            db::rusqlite::params![cx.clock.wall, member, who.shown(), key, about, number, i64::from(proved)],
        );
        self.done_answer(cx, i, &format!("{} {}", say(&self.settings, "appeals.sent", &[]), say(&self.settings, "appeals.will_hear", &[])));
    }

    /// Whether a ticket's appeal waits for a decision.
    pub(crate) fn appeal_undecided(&self, cx: &Cx<'_>, number: i64) -> bool {
        cx.db.query_row("SELECT COALESCE(outcome, '') FROM appeals WHERE ticket = ?1 ORDER BY id DESC LIMIT 1", [number], |r| r.get::<_, String>(0)).is_ok_and(|o| o.is_empty())
    }

    /// The command that lifts what a ticket's appeal is about: `!unmute`, `!pardon` (a kick) or `!unban`.
    fn appeal_lift(&self, cx: &Cx<'_>, number: i64) -> &'static str {
        let about: String = cx.db.query_row("SELECT about FROM appeals WHERE ticket = ?1 ORDER BY id DESC LIMIT 1", [number], |r| r.get(0)).unwrap_or_default();
        match about.as_str() {
            "mute" => "unmute",
            "kick" => "pardon",
            _ => "unban",
        }
    }

    /// Why this member can't decide a ticket's appeal (`None` when they can): every button on its card takes the rank of
    /// the command that lifts what's appealed, as Lift and Shorten always did; Deny and "Let them appeal again" took
    /// only staff until the audit of 4 December 2026.
    pub(crate) fn appeal_refused(&self, cx: &Cx<'_>, i: &Interaction, number: i64) -> Option<String> {
        let rank = self.rank_of(cx, i);
        self.refused_before_lift(cx, rank, self.appeal_lift(cx, number))
    }

    /// Lift it, or Shorten it (a form for how long, from now).
    pub(crate) fn appeal_press(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, ticket: &store::Ticket, action: &str) {
        let rank = self.rank_of(cx, i);
        let lift = self.appeal_lift(cx, number);
        if let Some(why) = self.refused_before_lift(cx, rank, lift) {
            self.answer(cx, i, &why, None);
            return;
        }
        if !self.appeal_undecided(cx, number) {
            self.answer(cx, i, "That appeal has been decided already.", None);
            return;
        }
        if action == "shorten" {
            self.form(cx, i, &format!("huragok:f:{number}:shorten"), "Shorten it", vec![text_box("time", "How long from now", "30m, 2h, 7d", true, false, ""), text_box("why", "Why (they're told)", "", false, true, "")]);
            return;
        }
        let member = self.as_member(cx, i, None);
        let words = format!("{} \"appeal accepted\"", ticket.player);
        let after = store::top_id(cx.db, "actions", "id");
        self.expect(cx, &ticket.player, &member.member, number);
        let by = self.who(cx, i).0;
        self.ask_vergil(member, lift, &words, Asked::Button { interaction: Box::new(i.clone()), ticket: number, action: "lift".into(), after, cut: rank < Rank::Admin, by });
    }

    /// Deny asks why, and whether they can ask again.
    pub(crate) fn appeal_deny_form(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64) {
        let usual = self.settings.number("appeals.cooldown_days");
        let mut choices = vec![("usual".to_owned(), if usual > 0.0 { format!("Yes, after the usual {usual} days") } else { "Yes, any time".to_owned() })];
        for days in [1, 7, 30, 90] {
            if f64::from(days) != usual {
                choices.push((days.to_string(), format!("Yes, after {days} day{}", if days == 1 { "" } else { "s" })));
            }
        }
        choices.push(("never".to_owned(), "No more appeals on this".to_owned()));
        // The usual wait comes picked: left as it comes, that's the wait
        let mut again = pick_box("again", "Can they appeal again?", &choices, true);
        again["component"]["options"][0]["default"] = json!(true);
        self.form(cx, i, &format!("huragok:f:{number}:appealdeny"), "Deny the appeal", vec![text_box("why", "Why (they're told)", "", false, true, ""), again]);
    }

    fn refused_before_lift(&self, cx: &Cx<'_>, rank: Rank, command: &str) -> Option<String> {
        match self.needed(cx, command) {
            None => Some(format!("!{command} is switched off here.")),
            Some(needed) if rank < needed => Some(format!("That's for {} and up.", needed.plural())),
            _ => None,
        }
    }

    /// A lift from an appeal's card took: it's decided, and they're told.
    pub(crate) fn appeal_lifted(&mut self, cx: &Cx<'_>, number: i64, who: &str) {
        self.strike_comes_off(cx, number, who);
        self.decide(cx, number, "lifted", who, "", "", None);
    }

    /// An appeal accepted against what Vergil did: its latest strike stops counting, so the next word starts where
    /// this one left off (`appeals.lift_clears_strike`). Against a person's act, the strikes stay as they are.
    fn strike_comes_off(&self, cx: &Cx<'_>, number: i64, who: &str) {
        if !self.settings.get("appeals.lift_clears_strike").as_bool().unwrap_or(true) {
            return;
        }
        let Some(key) = cx
            .db
            .query_row("SELECT player FROM appeals WHERE ticket = ?1 AND COALESCE(outcome, '') = '' ORDER BY id DESC LIMIT 1", [number], |r| r.get::<_, Option<i64>>(0))
            .ok()
            .flatten()
        else {
            return;
        };
        // What was appealed: their latest mute or ban (never a note the ledger keeps for itself, nor an event rule's)
        let source: Option<String> = cx
            .db
            .query_row(
                "SELECT source FROM actions WHERE player = ?1 AND kind IN ('ban', 'mute') AND ok = 1 AND dry_run = 0 AND source <> 'rule'
                 AND (evidence IS NULL OR (evidence NOT LIKE 'still muted:%' AND evidence NOT LIKE 'kicked on %')) ORDER BY id DESC LIMIT 1",
                [key],
                |r| r.get(0),
            )
            .ok();
        if source.as_deref() != Some("vergil") {
            return;
        }
        let by = who.replace('*', "");
        let _ = cx.db.execute(
            "UPDATE strikes SET pardoned = ?2, pardoned_by = ?3 WHERE id = (SELECT MAX(id) FROM strikes WHERE player = ?1 AND pardoned IS NULL)",
            db::rusqlite::params![key, cx.clock.wall, by],
        );
    }

    pub(crate) fn appeal_denied(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, why: &str, again: &str) {
        // Checked again as it's sent: a form made up by hand, or a rank changed since the form opened
        if let Some(refused) = self.appeal_refused(cx, i, number) {
            self.answer(cx, i, &refused, None);
            return;
        }
        if !self.appeal_undecided(cx, number) {
            self.answer(cx, i, "That appeal has been decided already.", None);
            return;
        }
        let again = match again {
            "never" => Some(NEVER),
            days if days.bytes().all(|b| b.is_ascii_digit()) && !days.is_empty() => days.parse::<i64>().ok().map(|d| cx.clock.wall + d * 86_400),
            _ => None,
        };
        let who = self.who(cx, i);
        self.decide(cx, number, "denied", who.as_str(), why, "", again);
        self.acknowledge_form(cx, i);
    }

    pub(crate) fn appeal_shortened(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64, ticket: &store::Ticket, length: &str, why: &str) {
        // A ban shortened is a kick with a time, as anything with a time is: lifted, then kicked that long. A kick
        // shortened is pardoned then kicked again (a moderator's to do), a mute unmuted then muted again
        let member = self.as_member(cx, i, None);
        let after = store::top_id(cx.db, "actions", "id");
        self.expect(cx, &ticket.player, &member.member, number);
        let rank = self.rank_of(cx, i);
        let by = self.who(cx, i).0;
        let _ = why;
        // What's lifted is what was appealed (a kick with a time is let back, as the Python version did), and the new
        // one goes on only once that's taken: a lift refused (whoever gave it outranks them) leaves nothing half done
        let about: String = cx.db.query_row("SELECT about FROM appeals WHERE ticket = ?1 ORDER BY id DESC LIMIT 1", [number], |r| r.get(0)).unwrap_or_default();
        let standing = self.standing(cx, &ticket.player);
        let (lift, again) = match about.as_str() {
            "mute" => ("unmute", "mute"),
            "kick" => ("pardon", "kick"),
            _ if standing.muted && !standing.banned => ("unmute", "mute"),
            _ => ("unban", "ban"),
        };
        // What the new time can be is checked before anything's lifted, so it's never half done: a moderator's kick
        // has its longest (Vergil's `automod.moderators_kick_at_most`)
        if again == "kick" && crate::ranks::in_game(&self.settings, rank) < Rank::Admin {
            let rows: Vec<(String, String)> = cx
                .db
                .prepare("SELECT key, value FROM settings WHERE scope = ''")
                .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            let most = vergil::Settings::from_rows(&rows).kick_at_most;
            if vergil::time::parse_time(length).is_ok_and(|t| t > most) {
                let _ = self.take_expected(cx, &ticket.player, &member.member);
                self.answer(cx, i, &format!("A moderator's kick lasts {} at most: an admin can make it longer.", vergil::time::describe_time(most)), None);
                return;
            }
        }
        let kick = Asked::Button { interaction: Box::new(i.clone()), ticket: number, action: format!("shorten:{length}"), after, cut: rank < Rank::Admin, by };
        let next = (member.clone(), again.to_owned(), format!("{} {length} \"appeal partly accepted\"", ticket.player), kick);
        let member_id = member.member.clone();
        self.ask_vergil(member, lift, &format!("{} \"appeal partly accepted\"", ticket.player), Asked::Then { interaction: Box::new(i.clone()), next: Box::new(next) });
        self.expect(cx, &ticket.player, &member_id, number);
    }

    /// It's decided: on its card, which is finished, and they're told by DM.
    #[allow(clippy::too_many_arguments)] // what a decision says
    pub(crate) fn decide(&mut self, cx: &Cx<'_>, number: i64, outcome: &str, who: &str, why: &str, length: &str, again: Option<i64>) {
        let Ok((member, player, about)) = cx.db.query_row(
            "SELECT a.member, COALESCE(p.player_id, ''), COALESCE(a.about, 'ban') FROM appeals a LEFT JOIN players p ON p.id = a.player WHERE a.ticket = ?1 AND COALESCE(a.outcome, '') = '' ORDER BY a.id DESC LIMIT 1",
            [number],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        ) else {
            return;
        };
        let _ = cx.db.execute("UPDATE appeals SET outcome = ?2, decided = ?3, again = ?4 WHERE ticket = ?1 AND COALESCE(outcome, '') = ''", db::rusqlite::params![number, outcome, cx.clock.wall, again]);
        let reason = if why.trim().is_empty() { String::new() } else { format!(": {}", clean(why)) };
        let (on_card, to_them) = if outcome == "denied" {
            match again {
                Some(NEVER) => (say(&self.settings, "appeals.again_never", &[]), say(&self.settings, "appeals.told_never", &[])),
                Some(when) => (say(&self.settings, "appeals.again_when", &[("when", &format!("<t:{when}:R>"))]), say(&self.settings, "appeals.told_again", &[("when", &format!("<t:{when}:R>"))])),
                None => {
                    let days = self.settings.number("appeals.cooldown_days");
                    if days > 0.0 {
                        let when = cx.clock.wall + (days * 86_400.0) as i64;
                        (say(&self.settings, "appeals.again_when", &[("when", &format!("<t:{when}:R>"))]), say(&self.settings, "appeals.told_again", &[("when", &format!("<t:{when}:R>"))]))
                    } else {
                        (String::new(), String::new())
                    }
                }
            }
        } else {
            (String::new(), String::new())
        };
        let length_words = vergil::time::parse_time(length).map(vergil::time::describe_time).unwrap_or_else(|_| length.to_owned());
        let line = say(&self.settings, &format!("appeals.{outcome}"), &[("who", who), ("why", &reason), ("length", &length_words)]);
        let line = [line, on_card].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
        self.add_line(cx, number, &line, true);
        if self.settings.text("appeals.tell_outcome") == "dm" && member.bytes().all(|b| b.is_ascii_digit()) && !member.is_empty() {
            let guild = self.facts.guild.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "the Discord".to_owned());
            let mut text = say(&self.settings, &format!("appeals.told_{outcome}"), &[
                ("discord", &clean(&guild)),
                ("what", &say(&self.settings, &format!("appeals.about_{about}"), &[])),
                ("player", self.tag(cx, &player, "", false).as_str()),
                ("why", &reason),
                ("length", &length_words),
            ]);
            if !to_them.is_empty() {
                text.push(' ');
                text.push_str(&to_them);
            }
            self.dm(cx, &member, json!({"content": crate::clean::cut(&text, 1900), "allowed_mentions": {"parse": []}}), "telling someone how their appeal went", Some(number));
        }
        self.finish(cx, number, State::Closed);
    }

    /// Closed with no decision: nothing more's wanted, it isn't held against them, and they hear, as they were told
    /// they would.
    pub(crate) fn appeal_closed(&mut self, cx: &Cx<'_>, number: i64) {
        self.decide(cx, number, "closed", "", "", "", None);
    }

    /// Whether this card's appeal was denied with a wait still going (or no more to come): what "Let them appeal
    /// again" is for.
    pub(crate) fn still_kept_out(&self, cx: &Cx<'_>, number: i64) -> bool {
        let row: Option<(String, Option<i64>, Option<i64>)> = cx.db.query_row("SELECT COALESCE(outcome, ''), again, decided FROM appeals WHERE ticket = ?1 ORDER BY id DESC LIMIT 1", [number], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok();
        let Some((outcome, again, decided)) = row else { return false };
        if outcome != "denied" {
            return false;
        }
        match again {
            Some(NEVER) => true,
            Some(when) => when > cx.clock.wall,
            None => decided.unwrap_or(0) + (self.settings.number("appeals.cooldown_days") * 86_400.0) as i64 > cx.clock.wall,
        }
    }

    /// Someone's changed their mind about the wait: they hear, as they've been told otherwise.
    pub(crate) fn let_again(&mut self, cx: &Cx<'_>, number: i64, who: &str) {
        if !self.still_kept_out(cx, number) {
            return;
        }
        let _ = cx.db.execute("UPDATE appeals SET again = 0 WHERE ticket = ?1 AND outcome = 'denied'", [number]);
        self.add_line(cx, number, &format!("{who} said they can appeal again"), true);
        self.show(cx, number);
        // They were told they couldn't: they hear they can (the Python version told them too)
        let member: Option<String> = cx.db.query_row("SELECT member FROM appeals WHERE ticket = ?1 ORDER BY id DESC LIMIT 1", [number], |r| r.get(0)).ok();
        if let Some(member) = member {
            let text = say(&self.settings, "appeals.told_again", &[("when", "now")]);
            self.dm(cx, &member, json!({"content": text, "allowed_mentions": {"parse": []}}), "telling them they can appeal again", Some(number));
        }
    }

    /// What they appealed lifted some other way (in game, say): that decides it. Whether it did. An event rule's act
    /// is never taken for their latest: it lifts nothing, and decides nothing here.
    pub(crate) fn appeal_case(&mut self, cx: &Cx<'_>, player: &str, pressed: Option<i64>) -> bool {
        if player.is_empty() {
            return false;
        }
        let Ok(Some(number)) = store::ongoing(cx.db, &format!("appeal:{player}")) else { return false };
        if Some(number) == pressed || !self.appeal_undecided(cx, number) || !self.what_stands(cx, player).is_empty() {
            return false;
        }
        let last: Option<(String, String)> = cx
            .db
            .query_row(
                "SELECT a.kind, a.by_name FROM actions a JOIN players p ON p.id = a.player WHERE p.player_id = ?1 AND a.source <> 'rule' ORDER BY a.id DESC LIMIT 1",
                [player],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let Some((kind, by)) = last else { return false };
        if !matches!(kind.as_str(), "unban" | "pardon" | "unmute") {
            return false;
        }
        self.decide(cx, number, "lifted", &clean(&by), "", "", None);
        true
    }

    // ---- Contact the staff --------------------------------------------------------------------------------------

    /// The button's form: what it's about, and what they need.
    pub(crate) fn contact_pressed(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.settings.on("contact.enabled") {
            self.answer(cx, i, &say(&self.settings, "contact.off", &[]), None);
            return;
        }
        let member = i.who().id();
        if let Ok(Some(open)) = store::ongoing(cx.db, &format!("contact:{member}"))
            && let Ok(Some(ticket)) = store::ticket(cx.db, open)
            && let Some(thread) = ticket.places.map(|p| p.thread).filter(|t| !t.is_empty())
        {
            self.answer(cx, i, &say(&self.settings, "contact.already", &[("thread", &format!("<#{thread}>"))]), None);
            return;
        }
        if let Ok(Some(until)) = store::cooldown(cx.db, &format!("contact:{member}"), cx.clock.wall) {
            self.answer(cx, i, &say(&self.settings, "contact.too_soon", &[("when", &format!("<t:{until}:R>"))]), None);
            return;
        }
        // Each as Discord takes a choice: never blank, 100 characters at most, and no two the same
        let mut categories: Vec<(String, String)> = Vec::new();
        for category in self.settings.list("contact.categories") {
            let category = crate::clean::cut(category.trim(), 100);
            if !category.is_empty() && !categories.iter().any(|(c, _)| *c == category) && categories.len() < 25 {
                categories.push((category.clone(), category));
            }
        }
        let mut boxes = Vec::new();
        if !categories.is_empty() {
            boxes.push(pick_box("category", &say(&self.settings, "contact.form_category", &[]), &categories, true));
        }
        boxes.push(text_box("text", &say(&self.settings, "contact.what", &[]), "", true, true, ""));
        let title = say(&self.settings, "contact.title", &[]);
        self.form(cx, i, "huragok:contact:form", &title, boxes);
    }

    /// The form sent: a private thread (only those brought in see it), then the member brought in, then the card.
    pub(crate) fn contact_sent(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let who = i.who();
        let member = who.id();
        let channel = self.channel_id(&self.settings.text("contact.channel"));
        let line = self.settings.kind("contact-opened");
        let card_goes = line.post && !self.channel_id(if line.channel.is_empty() { "reports" } else { &line.channel }).is_empty();
        if channel.is_empty() || !card_goes || self.blocked.contains_key("threads") {
            self.answer(cx, i, &say(&self.settings, "contact.failed", &[]), None);
            return;
        }
        let minutes = self.settings.number("contact.cooldown_minutes");
        if minutes > 0.0 {
            let _ = store::set_cooldown(cx.db, &format!("contact:{member}"), Some(cx.clock.wall + (minutes * 60.0) as i64));
        }
        let name = crate::clean::cut(&format!("{} · {}", say(&self.settings, "contact.title", &[]), vergil::tag::shown_name(&who.shown())), 100);
        let call = Call::new(Method::Post, format!("channels/{channel}/threads"), Some(json!({"name": name, "type": 12, "invitable": false, "auto_archive_duration": 10080})));
        let then = Then::ContactThread { member: member.clone(), name: who.shown(), category: i.field("category"), text: i.field("text") };
        self.put(cx, Queued::new(call, Priority::Answer, format!("channel:{channel}"), "a Contact the staff thread", then).tagged("threads"));
        self.done_answer(cx, i, "Your thread is being opened: you'll be brought into it in a moment.");
    }

    /// The thread made: the member brought in, what they said posted there (the staff's role mentioned, which brings
    /// them in), and the card.
    pub(crate) fn contact_thread_made(&mut self, cx: &Cx<'_>, member: &str, name: &str, category: &str, text: &str, data: &Value) {
        let thread = data.get("id").map(crate::model::id_of).unwrap_or_default();
        if thread.is_empty() {
            return;
        }
        let call = Call::new(Method::Put, format!("channels/{thread}/thread-members/{member}"), None);
        self.put(cx, Queued::new(call, Priority::Answer, format!("channel:{thread}"), "bringing someone into their thread", Then::ThreadMember));
        let line = say(&self.settings, "contact.opened", &[
            ("member", &format!("**{}** (<@{member}>)", clean(name))),
            ("category", &if category.is_empty() { String::new() } else { format!(" ({})", clean(category)) }),
        ]);
        let mut card = Card::new("contact-opened", line, heading(&self.settings, "citizens", "Someone needs the staff"), lore::Part::Vergil);
        if !text.is_empty() {
            card.fields.push((say(&self.settings, "contact.what", &[]), crate::clean::cut(&clean(text), crate::card::MOST_FIELD)));
        }
        card.owner = Owner::People;
        card.problem = format!("contact:{member}");
        let number = self.open_as(cx, card, "reports");
        if let Some(number) = number
            && let Ok(Some(ticket)) = store::ticket(cx.db, number)
            && let Some(mut places) = ticket.places
        {
            places.thread = thread.clone();
            let _ = store::set_places(cx.db, number, &places);
        }
        // What they said, in the thread: the staff's roles mentioned, which brings them in; a Close for them and staff
        let roles = self.settings.list("contact.thread_role");
        let mention = self.mentions(&roles);
        let mut body = json!({"content": crate::clean::cut(&format!("<@{member}> {mention}\n{}", clean(text)), 1990), "allowed_mentions": {"users": [member], "roles": roles.iter().filter_map(|r| self.pinged_role(r).map(|r| r.id.clone())).collect::<Vec<_>>()}});
        if let Some(number) = number {
            body["components"] = json!([{"type": 1, "components": [{"type": 2, "style": 2, "label": say(&self.settings, "button.close", &[]), "custom_id": format!("huragok:contact:close:{number}")}]}]);
        }
        let call = Call::new(Method::Post, format!("channels/{thread}/messages"), Some(body));
        self.put(cx, Queued::new(call, Priority::Answer, format!("channel:{thread}"), "what someone asked the staff", Then::Nothing));
    }

    /// Close, inside a Contact thread: for whoever opened it, and the staff who may close tickets.
    pub(crate) fn contact_close_pressed(&mut self, cx: &Cx<'_>, i: &Interaction, number: i64) {
        let ticket = store::ticket(cx.db, number).ok().flatten().filter(|t| t.state.live() && t.problem.starts_with("contact:"));
        let Some(ticket) = ticket else {
            self.answer(cx, i, "That's been closed already.", None);
            return;
        };
        if ticket.problem != format!("contact:{}", i.who().id()) && !self.can_close(cx, self.rank_of(cx, i)) {
            self.answer(cx, i, "That's for whoever opened this, and the staff.", None);
            return;
        }
        let who = self.who(cx, i);
        self.close(cx, number, who.as_str(), "contact.closed");
        self.done_answer(cx, i, "Closed.");
    }

    /// A Contact thread being closed: its transcript kept (D22: read back once the bot may read what people said), and
    /// it's said in the thread, before it's locked.
    pub(crate) fn contact_closing(&mut self, cx: &Cx<'_>, ticket: &store::Ticket, who: &str) {
        let Some(thread) = ticket.places.as_ref().map(|p| p.thread.clone()).filter(|t| !t.is_empty()) else { return };
        if self.settings.get("contact.transcript").as_bool().unwrap_or(true) {
            if self.facts.intent_on(crate::facts::MESSAGE_CONTENT) {
                self.read_transcript(cx, ticket.id, &thread, Vec::new(), 0);
            } else {
                // Its words would read back as nothing
                let line = say(&self.settings, "contact.no_transcript", &[]);
                self.add_line(cx, ticket.id, &line, false);
            }
        }
        let body = json!({"content": say(&self.settings, "contact.closed", &[("who", &clean(who))]), "allowed_mentions": {"parse": []}});
        let call = Call::new(Method::Post, format!("channels/{thread}/messages"), Some(body));
        self.put(cx, Queued::new(call, Priority::Answer, format!("channel:{thread}"), "saying a Contact thread's closed", Then::Nothing));
    }

    /// One page of a closed thread's messages asked for, older than what's been read: through the outbox, as Chat.
    fn read_transcript(&mut self, cx: &Cx<'_>, ticket: i64, thread: &str, so_far: Vec<Value>, pages: u32) {
        let before = so_far.last().and_then(|m| m.get("id")).map(crate::model::id_of).map(|id| format!("&before={id}")).unwrap_or_default();
        let call = Call::new(Method::Get, format!("channels/{thread}/messages?limit={TRANSCRIPT_PAGE}{before}"), None);
        let then = Then::TranscriptPage { ticket, thread: thread.to_owned(), so_far, pages: pages + 1 };
        self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{thread}"), "reading a Contact thread for its transcript", then));
    }

    /// A page of a closed thread read: the next asked for, or, with all of it (or [`TRANSCRIPT_PAGES`] pages), the
    /// transcript posted as a file where the ticket's card ends up.
    pub(crate) fn transcript_page(&mut self, cx: &Cx<'_>, ticket: i64, thread: &str, mut so_far: Vec<Value>, pages: u32, data: &Value) {
        let page = data.as_array().cloned().unwrap_or_default();
        let full = page.len() >= TRANSCRIPT_PAGE;
        so_far.extend(page);
        if full && pages < TRANSCRIPT_PAGES {
            self.read_transcript(cx, ticket, thread, so_far, pages);
            return;
        }
        so_far.reverse(); // oldest first
        let text = transcript(&so_far);
        let channel = self.channel_id(&self.keeps_in(cx, ticket));
        if channel.is_empty() {
            let line = say(&self.settings, "contact.transcript_failed", &[("why", "nowhere to keep it")]);
            self.add_line(cx, ticket, &line, false);
            return;
        }
        let number = say(&self.settings, "ticket.number", &[("number", &ticket.to_string())]);
        let body = json!({"content": say(&self.settings, "contact.transcript", &[("ticket", &number)]), "allowed_mentions": {"parse": []}});
        let file = crate::rest::File::new(&format!("ticket-{ticket}.txt"), text.into_bytes());
        let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body)).with_files(vec![file]);
        let then = Then::TranscriptKept { ticket, channel: channel.clone() };
        self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{channel}"), "a Contact thread's transcript", then).tagged(format!("channel:{channel}")));
    }

    /// A transcript posted: its link on the ticket, for the record.
    pub(crate) fn transcript_kept(&mut self, cx: &Cx<'_>, ticket: i64, channel: &str, data: &Value) {
        let message = data.get("id").map(crate::model::id_of).unwrap_or_default();
        let link = format!("https://discord.com/channels/{}/{channel}/{message}", self.settings.guild());
        let line = say(&self.settings, "contact.transcript_line", &[("link", &link)]);
        self.add_line(cx, ticket, &line, false);
    }

    /// Quiet Contact threads closed: nothing said in them for `close_after_days` (their last message's time, read
    /// through the outbox, once an hour at most a thread).
    pub(crate) fn contact_sweep(&mut self, cx: &Cx<'_>) {
        let days = self.settings.number("contact.close_after_days");
        if days <= 0.0 {
            return;
        }
        for ticket in store::tickets_where(cx.db, "t.state IN ('open', 'active') AND t.problem LIKE 'contact:%'", &[]).unwrap_or_default() {
            // Its card untouched that long, then what's been said in the thread: someone writing there keeps it open
            if cx.clock.wall - ticket.touched < (days * 86_400.0) as i64 {
                continue;
            }
            let Some(thread) = ticket.places.as_ref().map(|p| p.thread.clone()).filter(|t| !t.is_empty()) else { continue };
            let key = format!("contact-read:{}", ticket.id);
            if store::cooldown(cx.db, &key, cx.clock.wall).ok().flatten().is_some() || self.outbox.has_key(&key) {
                continue;
            }
            let _ = store::set_cooldown(cx.db, &key, Some(cx.clock.wall + 3600));
            let call = Call::new(Method::Get, format!("channels/{thread}"), None);
            self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{thread}"), "looking at a Contact thread", Then::ContactQuiet { ticket: ticket.id }).keyed(&key));
        }
    }

    /// A Contact thread read: closed if nothing's been said in it for `close_after_days`.
    pub(crate) fn contact_quiet(&mut self, cx: &Cx<'_>, number: i64, data: &Value) {
        let days = self.settings.number("contact.close_after_days");
        let Ok(Some(ticket)) = store::ticket(cx.db, number) else { return };
        if days <= 0.0 || !ticket.state.live() {
            return;
        }
        let last = data.get("last_message_id").filter(|v| !v.is_null()).or_else(|| data.get("id")).map(crate::model::id_of).unwrap_or_default();
        let said = crate::model::made_at(&last).unwrap_or(ticket.opened).max(ticket.opened);
        if cx.clock.wall - said >= (days * 86_400.0) as i64 {
            let who = format!("Nobody's said anything for {days} days, so Huragok");
            self.close(cx, number, &who, "contact.closed");
        }
    }
}

/// A transcript's page: Discord's most (100).
const TRANSCRIPT_PAGE: usize = 100;
/// A transcript reads this many pages at most (1,000 messages; the Python version's `PAGES`).
const TRANSCRIPT_PAGES: u32 = 10;
/// The kinds of message that are someone saying something: plainly, or as a reply (the Python version's `SAID`).
const SAID: [u64; 2] = [0, 19];

/// A closed Contact thread's transcript (the Python version's `Contact.transcript`): what people said, oldest first, a
/// line each, `[YYYY-MM-DD HH:MM] Name: words files`, in UTC. Discord's own notices (someone added) are left out; what's
/// in an embed counts, as that's where the opening message says what they asked. Each is named as they're shown here.
pub fn transcript(messages: &[Value]) -> String {
    let mut lines = Vec::new();
    for message in messages {
        if !SAID.contains(&message.get("type").and_then(Value::as_u64).unwrap_or(0)) {
            continue;
        }
        let id = message.get("id").map(crate::model::id_of).unwrap_or_default();
        let when = crate::model::made_at(&id)
            .and_then(|at| jiff::Timestamp::from_second(at).ok())
            .map(|at| at.strftime("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or("").to_owned();
        let author = message.get("author");
        let nick = message.get("member").and_then(|m| m.get("nick"));
        let name = [nick, author.and_then(|a| a.get("global_name")), author.and_then(|a| a.get("username"))]
            .into_iter()
            .map(text)
            .find(|name| !name.is_empty())
            .unwrap_or_else(|| "?".to_owned());
        let mut words = vec![text(message.get("content"))];
        for embed in message.get("embeds").and_then(Value::as_array).into_iter().flatten() {
            words.push(format!("{}: {}", text(embed.get("title")), text(embed.get("description"))));
        }
        let files: Vec<String> = message.get("attachments").and_then(Value::as_array).into_iter().flatten().map(|f| text(f.get("url"))).collect();
        let line = format!("[{when}] {name}: {} {}", words.join(" ").trim(), files.join(" "));
        lines.push(line.trim_end().to_owned());
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `<@id>` beside a Discord reporter's name: who it really is, as a name is anyone's to choose (it can't ping: nothing
/// posted allows it).
fn mention(reporter: &str) -> String {
    reporter.strip_prefix("discord:").map_or_else(String::new, |id| format!(" (<@{id}>)"))
}

/// A player's name and the rest: a quoted name (spaces and all), else the first word.
fn split_player(text: &str) -> (String, String) {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return (rest[..end].to_owned(), rest[end + 1..].trim().to_owned());
    }
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    (first.to_owned(), rest.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_name_with_spaces_is_quoted() {
        assert_eq!(split_player("\"Big Bob\" was rude"), ("Big Bob".to_owned(), "was rude".to_owned()));
        assert_eq!(split_player("Bravo spam"), ("Bravo".to_owned(), "spam".to_owned()));
    }
}
