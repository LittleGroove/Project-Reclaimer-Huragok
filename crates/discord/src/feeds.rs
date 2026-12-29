//! Feeds: what happened, posted where it should be (the Python version's `feeds.py` and `cards.py`). Each happening
//! becomes a [`Card`]; this decides whether it's wanted, where it goes and how often.
//!
//! **The database is the source.** Moderation, strikes, the tickets Vergil opens (`vergil-heard`,
//! `vergil-name-asked`) and the probationary moderators' requests are followed from their tables by number, where
//! following left off kept in `discord_posts` (`follow:<table>`): nothing is posted twice through a restart, and
//! nothing of the past is posted when the bot is switched on. What only the service sees (a server's crash, its
//! start, a join, a vote) comes as a [`Happened`].
//!
//! - **The channel decides what it becomes** (`settings::Shape`): a ticket, a line in a log (a card filed away when
//!   it's about a player), or a post; a kind's own `shape` overrules it.
//! - **Nothing floods**: the first of a burst posts at once, the rest of `merge_seconds` become one when it's over.
//! - **An ongoing problem on a server is one ticket** (its `problem`), added to at most once per `repeat_minutes`,
//!   and closed with how long it lasted when it's over. Performance alerts wait `grace_seconds` after a start. The
//!   repeat windows and the grace are kept in `cooldowns`, so a restart never posts them again (X6).
//! - **A private feed never posts where @everyone can read** (unless `feeds.public` says it's meant).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::bot::{Bot, Burst, Cx, Happened, Then};
use crate::card::{Card, Owner, Reach};
use crate::clean::{clean, tagged};
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};
use crate::settings::Shape;
use crate::store;
use crate::texts::{heading, say};

/// Problem kinds: one ticket a server, closed when it's back.
const PROBLEM_KINDS: [&str; 7] = ["crashed", "faulted", "hung", "start-failed", "slow", "watchdog-restart", "restart-loop"];
/// What the grace after a start holds back.
const SLOW_KINDS: [&str; 2] = ["slow", "watchdog-restart"];
/// A join with no name (0.10) waits this long for it.
const NAME_WAIT: Duration = Duration::from_secs(60);
/// How like a staff member's a name has to be, to say so.
const LOOKALIKE: f64 = 0.85;
/// Each table followed, at most this many rows a look.
const FOLLOW_AT_ONCE: i64 = 200;

/// The feed a kind belongs to, and whether that's switched on: `feed.<name>.enabled`.
fn feed_of(kind: &str) -> &str {
    kind.split('-').next().unwrap_or("")
}

/// How a ledger row's source is named in `feed.moderation.sources`.
fn source_name(source: &str, member: bool) -> &'static str {
    if member {
        return "discord";
    }
    match source {
        "command" => "!",
        "game" => "/",
        "vergil" | "chat" => "vergil",
        "vote" => "vote",
        "console" | "server" => "console",
        "huragok" => "window",
        "discord" => "discord",
        "rule" => "rule",
        _ => "",
    }
}

/// What a name looks like at a glance: no accents, capitals or spacing; 0 the same as o, 1 and I as l.
fn skeleton(name: &str) -> String {
    vergil::text::plain_name(name)
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' | '|' | '!' => 'l',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            other => other,
        })
        .filter(|c| !c.is_whitespace() && !"_-.".contains(*c))
        .collect()
}

/// How alike two names are (Python's `difflib` ratio, as two strings' longest common pieces).
fn alike(a: &str, b: &str) -> f64 {
    fn matched(a: &[char], b: &[char]) -> usize {
        if a.is_empty() || b.is_empty() {
            return 0;
        }
        let (mut best, mut at_a, mut at_b) = (0, 0, 0);
        for i in 0..a.len() {
            for j in 0..b.len() {
                let mut k = 0;
                while i + k < a.len() && j + k < b.len() && a[i + k] == b[j + k] {
                    k += 1;
                }
                if k > best {
                    (best, at_a, at_b) = (k, i, j);
                }
            }
        }
        if best == 0 {
            return 0;
        }
        best + matched(&a[..at_a], &b[..at_b]) + matched(&a[at_a + best..], &b[at_b + best..])
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    2.0 * matched(&a, &b) as f64 / (a.len() + b.len()) as f64
}

impl Bot {
    // ---- following the tables --------------------------------------------------------------------------------

    fn pointer(&self, cx: &Cx<'_>, name: &str) -> Option<i64> {
        store::post(cx.db, &format!("follow:{name}")).ok().flatten().and_then(|(_, value, _)| value).and_then(|v| v.parse().ok())
    }

    fn set_pointer(&self, cx: &Cx<'_>, name: &str, value: i64) {
        let _ = store::set_post(cx.db, &format!("follow:{name}"), None, Some(&value.to_string()), cx.clock.wall);
    }

    /// Where following starts: where it left off, or now (nothing of the past is posted).
    pub(crate) fn start_following(&mut self, cx: &Cx<'_>) {
        for (name, table, column) in [
            ("actions", "actions", "id"),
            ("strikes", "strikes", "id"),
            ("tickets", "tickets", "id"),
            ("lines", "ticket_lines", "rowid"),
            ("requests", "requests", "id"),
            ("decided", "requests", "COALESCE(decided, 0)"),
            ("names", "banned_names", "id"),
            ("findings", "findings", "id"),
            ("findings-seen", "findings", "COALESCE(seen, 0)"),
        ] {
            if self.pointer(cx, name).is_none() {
                self.set_pointer(cx, name, store::top_id(cx.db, table, column));
            }
        }
    }

    /// What's new in the tables, delivered.
    pub(crate) fn follow(&mut self, cx: &Cx<'_>) {
        self.follow_actions(cx);
        self.follow_strikes(cx);
        self.follow_tickets(cx);
        self.follow_requests(cx);
        self.follow_names(cx);
        self.follow_findings(cx);
        self.follow_games(cx);
        self.follow_seasons(cx);
    }

    fn follow_actions(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "actions").unwrap_or(0);
        type Row = (i64, String, Option<String>, Option<i64>, Option<i64>, String, String, Option<String>, String, String, Option<i64>, Option<String>, bool, bool, Option<String>, Option<String>, bool, i64, Option<(String, bool)>, bool);
        let rows: Vec<Row> = cx
            .db
            .prepare(
                "SELECT a.id, a.kind, p.player_id, a.server, a.on_server, a.reach, a.by_name, a.by_member, a.source, a.reason, a.duration,
                        a.evidence, a.dry_run, a.ok, a.reply, a.picked_as,
                        EXISTS (SELECT 1 FROM strikes s WHERE s.action = a.id)
                          OR (a.kind = 'mute' AND EXISTS (SELECT 1 FROM strikes s JOIN actions k ON k.id = s.action
                              WHERE k.kind IN ('kick', 'ban') AND k.id < a.id AND k.player IS a.player AND k.time = a.time
                                AND k.evidence IS a.evidence)),
                        a.time, m.kind, m.shadow,
                        a.kind = 'unmute' AND coalesce((SELECT l.shadow FROM mutes l WHERE l.player = a.player AND l.time <= a.time ORDER BY l.id DESC LIMIT 1), 0) = 1
                 FROM actions a LEFT JOIN players p ON p.id = a.player
                 LEFT JOIN mutes m ON m.id = (SELECT max(id) FROM mutes WHERE action = a.id)
                 WHERE a.id > ?1 ORDER BY a.id LIMIT ?2",
            )
            .and_then(|mut s| {
                s.query_map(db::rusqlite::params![from, FOLLOW_AT_ONCE], |r| {
                    // A mute's kind and shadow (P15), as its row in `mutes` keeps them
                    let how = r.get::<_, Option<String>>(18)?.map(|kind| Ok::<_, db::rusqlite::Error>((kind, r.get::<_, Option<i64>>(19)?.unwrap_or(0) != 0))).transpose()?;
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get::<_, i64>(12)? != 0, r.get::<_, i64>(13)? != 0, r.get(14)?, r.get(15)?, r.get(16)?, r.get(17)?, how, r.get::<_, Option<i64>>(20)?.unwrap_or(0) != 0))
                })?
                .collect()
            })
            .unwrap_or_default();
        for (id, kind, player, server, on_server, reach, by_name, by_member, source, reason, duration, evidence, dry, ok, reply, picked, struck, time, how, shadow_lifted) in rows {
            self.set_pointer(cx, "actions", id);
            if dry || struck || self.settings.mode() != "bot" {
                // What Vergil would have done is a strike's; a strike's own act is its card. A "kick, then mute" step's
                // mute is a case of its own beside the kick's (audit 2026-12-07, A2), known as Vergil's lifting knows it
                // (`Book::lift_mutes_of`: the same player, time and evidence, right after): its strike's too, never a
                // "Vergil muted Bravo" in the feed (Vergil's fixer, December 2026)
                continue;
            }
            let player = player.unwrap_or_default();
            // A VPN allowance given or taken back (P12): in no channel at all. It says a player uses a VPN, or names an
            // address (private: only staff's private answers name one); the ledger and the window keep it
            if matches!(kind.as_str(), "vpnallow" | "vpnrevoke") {
                continue;
            }
            // A staff command's (`!team`, `!shuffle`, `!savegame`): a line in the server's feed, never a card about a
            // person or a ticket (nobody's in trouble)
            if matches!(kind.as_str(), "team" | "shuffle" | "save") {
                if let Some(server) = on_server.or(server) {
                    // An event rule's said as a rule's, its reason naming the rule ("to red team (rule: …)", "rule: …")
                    let rule = source == vergil::action::RULE_SOURCE;
                    let by = if rule { "A rule".to_owned() } else { clean(&by_name) };
                    let line = match kind.as_str() {
                        "team" => format!("{by} moved {} {}", clean(&self.name_of(cx, &player, "")), clean(&reason)),
                        "shuffle" if rule => format!("{by} shuffled the teams ({})", clean(&reason)),
                        "shuffle" => format!("{by} shuffled the teams"),
                        _ => format!("{by} saved the game"),
                    };
                    self.feed_line(cx, server, "moderation", line.trim_end());
                }
                continue;
            }
            // What a mute silences, and a shadow mute (P15): a shadow mute is never in a server's feed channel, which
            // its players may read (they aren't told); the staff's card says it. Nor is its lifting: an unmute of
            // someone whose last mute was a shadow one would tell them of the mute (decided 22 December
            // 2026; the audit of 7 December's design question 2, A)
            let how = how.map(|(kind, shadow)| vergil::MuteHow { kind: vergil::MuteKind::parse(&kind).unwrap_or_default(), shadow }).unwrap_or_default();
            // An event rule's kick or mute (the host, 26 December 2026; `design/event-rules-next.md`): shown, as a
            // rule's, never worded as staff's; and it decides nothing here (no report upheld, no appeal decided, no
            // incident of staff's joined)
            let rule = source == vergil::action::RULE_SOURCE;
            let rule_lasting = duration.map(|d| format!(" (for {})", vergil::time::describe_time(d as u64))).unwrap_or_default();
            // The server's feed channel hears of it too
            let shown_kind = if kind == "ban" && duration.is_some() { "kick" } else { kind.as_str() };
            if let Some(server) = on_server.or(server).filter(|_| !how.shadow && !shadow_lifted) {
                let line = if rule {
                    // Its reason says it whole: "removed by rule “Not the real John Halo”: change your name"
                    format!("{} {}{rule_lasting}", clean(&self.name_of(cx, &player, "")), clean(&reason))
                } else {
                    format!("{} {} {}", clean(&by_name), crate::serverfeed::verb(shown_kind), clean(&self.name_of(cx, &player, "")))
                };
                self.feed_line(cx, server, "moderation", &line);
            }
            if source == "vergil" && evidence.as_deref().is_some_and(|e| e.starts_with("name: ")) {
                // Vergil's name kick: a line of its own, as it's nobody's decision
                let name = evidence.as_deref().unwrap_or("").trim_start_matches("name: ").to_owned();
                let line = say(&self.settings, "vergil.name_kick", &[("player", tagged(&name, &player, "", "", true).as_str()), ("caught", "a banned name")]);
                let mut card = Card::new("vergil-name-kick", line, heading(&self.settings, "citizens", "Name kick"), lore::Part::Vergil).about(&player, &name);
                if let Some(s) = server {
                    let name = self.server_name(cx, s);
                    card = card.on(s, &name);
                }
                self.deliver(cx, card);
                continue;
            }
            if source == "vergil" {
                continue;
            }
            let member = by_member.clone().unwrap_or_default();
            let pressed = if member.is_empty() { None } else { self.take_expected(cx, &player, &member) };
            self.of_player(cx, &player, pressed);
            if !rule {
                let on_report = self.report_case(cx, &player, pressed);
                let on_appeal = self.appeal_case(cx, &player, pressed);
                if pressed.is_some() || on_report || on_appeal {
                    continue; // that card's: the one incident
                }
            }
            let verb = match shown_kind {
                "warn" | "mute" | "unmute" | "kick" | "ban" | "unban" | "pardon" => shown_kind,
                _ => continue,
            };
            let name = self.name_of(cx, &player, "");
            let where_on = on_server.map(|s| self.server_name(cx, s)).unwrap_or_default();
            let by = self.actor(cx, &by_name, by_member.as_deref());
            let lasting = match (verb, duration) {
                ("mute" | "ban" | "kick", Some(d)) => format!(" for {}", vergil::time::describe_time(d as u64)),
                _ => String::new(),
            };
            let shown_reason = vergil::action::plain_kick_reason(&reason);
            let mut line = if rule {
                say(&self.settings, "moderation.rule", &[
                    ("player", tagged(&name, &player, &where_on, "", true).as_str()),
                    ("reason", &clean(&reason)),
                    ("lasting", &rule_lasting),
                ])
            } else {
                say(&self.settings, &format!("moderation.{verb}"), &[
                    ("by", by.as_str()),
                    ("player", tagged(&name, &player, &where_on, "", true).as_str()),
                    ("lasting", &lasting),
                    ("reason", &if shown_reason.is_empty() { String::new() } else { format!(" ({})", clean(&shown_reason)) }),
                ])
            };
            if verb == "mute" && !how.plain() {
                let mut said = Vec::new();
                if how.kind != vergil::MuteKind::All {
                    said.push(format!("{} only", how.kind.word()));
                }
                if how.shadow {
                    said.push("shadow: they aren't told".to_owned());
                }
                line.push_str(&say(&self.settings, "moderation.how", &[("how", &said.join(", "))]));
            }
            if let Some(handle) = picked.filter(|p| p.starts_with('#') || p.starts_with('@')) {
                line.push_str(&say(&self.settings, "moderation.picked", &[("handle", &clean(&handle))]));
            }
            if !ok {
                let why = reply.map(|r| format!(" ({})", clean(&r))).unwrap_or_default();
                line = say(&self.settings, "moderation.failed", &[("what", &line), ("why", &why)]);
            }
            let notice = match verb {
                "kick" | "ban" => "crime",
                "mute" | "warn" => "clean",
                _ => "citizens",
            };
            let title = match verb {
                "pardon" => "Let back".to_owned(),
                other if rule => format!("{}{} by a rule", other[..1].to_uppercase(), &other[1..]),
                other => format!("{}{}", other[..1].to_uppercase(), &other[1..]),
            };
            let kind_name = format!("moderation-{verb}");
            let mut card = Card::new(&kind_name, line, heading(&self.settings, notice, &title), lore::Part::Vergil).about(&player, &name);
            if let Some(s) = server.or(on_server) {
                let n = self.server_name(cx, s);
                card = card.on(s, &n);
            }
            card.reach = if reach == "every" && verb != "warn" { Reach::Every } else { Reach::Only };
            card.case = id;
            if self.settings.get("tickets.case_numbers").as_bool().unwrap_or(true) {
                card.footer = format!("{} {id}", say(&self.settings, "moderation.case", &[]));
            }
            card.source = source_name(&source, !member.is_empty()).to_owned();
            card.merge = true;
            // A rule's act is Huragok's, never a person's doing: on the record all the same, but no incident a member of
            // staff's later act joins (`latest_of` takes people's)
            card.owner = if rule { Owner::Huragok } else { Owner::People };
            card.decided = true;
            let lines = self.settings.number("tickets.evidence_lines") as usize;
            if !player.is_empty() && lines > 0 {
                let said = self.said_before(cx, &player, lines, time);
                if !said.is_empty() {
                    card.fields.push((say(&self.settings, "moderation.said", &[]), crate::clean::cut(&said.join("\n"), crate::card::MOST_FIELD)));
                }
            }
            self.deliver(cx, card);
        }
    }

    /// Whoever did something, for a card: a member of this Discord by their name here, else as the record has them.
    pub(crate) fn actor(&self, cx: &Cx<'_>, by_name: &str, member: Option<&str>) -> crate::clean::Shown {
        if let Some(member) = member
            && let Some((player, _)) = crate::links::player_of(cx.db, member)
        {
            let tag = self.tag(cx, &player, "", false);
            let name = crate::clean::member_name(by_name);
            if self.name_of(cx, &player, "").to_lowercase() == name.to_lowercase() {
                return tag;
            }
            return crate::clean::Shown(format!("{} ({tag})", clean(&name)));
        }
        crate::clean::Shown(clean(if by_name.is_empty() { "someone" } else { by_name }))
    }

    /// The last of what they said before a moment, oldest first, on any server: read as tonight's words, by someone
    /// deciding what to do, so only `evidence_minutes` back.
    pub(crate) fn said_before(&self, cx: &Cx<'_>, player: &str, lines: usize, before: i64) -> Vec<String> {
        let since = before - (self.settings.number("tickets.evidence_minutes") * 60.0) as i64;
        let Some(key) = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key) else { return Vec::new() };
        let mut rows: Vec<(i64, String)> = cx
            .db
            .prepare("SELECT time, text FROM chat WHERE player = ?1 AND time <= ?2 AND time >= ?3 ORDER BY time DESC, rowid DESC LIMIT ?4")
            .and_then(|mut s| s.query_map(db::rusqlite::params![key, before, since, lines as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        rows.reverse();
        rows.into_iter().map(|(time, text)| format!("{} ({})", clean(&text), how_long_before(before - time))).collect()
    }

    /// The server's last lines of chat, for a call: each by their tag.
    pub(crate) fn recent_chat(&self, cx: &Cx<'_>, server: i64, lines: usize) -> Vec<String> {
        let now = cx.clock.wall;
        let since = now - (self.settings.number("tickets.evidence_minutes") * 60.0) as i64;
        let mut rows: Vec<(i64, Option<String>, String, String)> = cx
            .db
            .prepare(
                "SELECT c.time, p.player_id, c.name, c.text FROM chat c LEFT JOIN players p ON p.id = c.player
                 WHERE c.server = ?1 AND c.time >= ?2 ORDER BY c.time DESC, c.rowid DESC LIMIT ?3",
            )
            .and_then(|mut s| s.query_map(db::rusqlite::params![server, since, lines as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect())
            .unwrap_or_default();
        rows.reverse();
        let server_name = self.server_name(cx, server);
        rows.into_iter()
            .map(|(time, id, name, text)| format!("{}: {} ({})", tagged(&name, &id.unwrap_or_default(), &server_name, "", false), clean(&text), how_long_before(now - time)))
            .collect()
    }

    fn follow_strikes(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "strikes").unwrap_or(0);
        type Row = (i64, Option<i64>, String, String, i64, i64, String, Option<String>, String, bool, Option<String>, Option<i64>, Option<i64>, bool);
        let rows: Vec<Row> = cx
            .db
            .prepare(
                "SELECT s.id, s.server, p.player_id, p.name, s.rule, s.step, s.source, s.evidence, s.by_name, s.dry_run, s.does, s.duration, s.kick, s.ok
                 FROM strikes s JOIN players p ON p.id = s.player WHERE s.id > ?1 ORDER BY s.id LIMIT ?2",
            )
            .and_then(|mut s| {
                s.query_map(db::rusqlite::params![from, FOLLOW_AT_ONCE], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get::<_, i64>(9)? != 0, r.get(10)?, r.get(11)?, r.get(12)?, r.get::<_, Option<i64>>(13)?.is_none_or(|v| v != 0)))
                })?
                .collect()
            })
            .unwrap_or_default();
        for (id, server, player, name, rule, step, source, evidence, by, dry, does, duration, _kick, ok) in rows {
            self.set_pointer(cx, "strikes", id);
            if self.settings.mode() != "bot" {
                continue;
            }
            let rule_name: String = cx.db.query_row("SELECT name FROM word_rules WHERE id = ?1", [rule], |r| r.get(0)).unwrap_or_else(|_| format!("rule {rule}"));
            let action = match (does.as_deref(), duration) {
                (Some("mute"), Some(d)) => format!("muted for {}", vergil::time::describe_time(d as u64)),
                (Some("mute" | "mute_for_good"), None) => "muted for good".to_owned(),
                (Some("shadow_mute"), Some(d)) => format!("shadow-muted for {} (not told)", vergil::time::describe_time(d as u64)),
                (Some("shadow_mute" | "shadow_mute_for_good"), None) => "shadow-muted for good (not told)".to_owned(),
                (Some("kick"), Some(d)) => format!("kicked for {}", vergil::time::describe_time(d as u64)),
                (Some("kick"), None) => "kicked".to_owned(),
                (Some("kick_then_mute"), _) => "kicked, then muted".to_owned(),
                (Some("ban"), _) => "banned for good".to_owned(),
                (Some(other), _) => other.to_owned(),
                (None, _) => String::new(),
            };
            let action = if action.is_empty() { action } else { format!("{action}{}", say(&self.settings, "vergil.everywhere", &[])) };
            // Vergil's own: a word in chat, or a finding acting through its rule (D35, P16)
            let manual = !matches!(source.as_str(), "chat" | "finding");
            let server_name = server.map(|s| self.server_name(cx, s)).unwrap_or_default();
            let player_tag = tagged(&self.name_of(cx, &player, &name), &player, "", "", true);
            let number = step.to_string();
            let key = if dry { "vergil.would" } else if manual { "vergil.strike_by" } else { "vergil.strike" };
            let mut line = say(&self.settings, key, &[("by", &clean(&by)), ("player", player_tag.as_str()), ("number", &number), ("rule", &clean(&rule_name)), ("action", &action)]);
            if !dry && !ok {
                line = say(&self.settings, "moderation.failed", &[("what", &line), ("why", "")]);
            }
            let note = evidence.unwrap_or_default();
            let title = if dry { "Would have" } else { "Strike" };
            let kind = if dry { "vergil-would" } else { "vergil-strike" };
            let mut card = Card::new(kind, line, heading(&self.settings, "hero", title), lore::Part::Vergil);
            if let Some(s) = server {
                card = card.on(s, &server_name);
            }
            if !note.is_empty() {
                card.fields.push((say(&self.settings, if manual { "vergil.why" } else { "vergil.said" }, &[]), crate::clean::cut(&clean(&note), crate::card::MOST_FIELD)));
            }
            card.rule = rule.to_string();
            if dry {
                card.merge = true;
                self.deliver(cx, card);
                continue;
            }
            card = card.about(&player, &name);
            card.reach = Reach::Player;
            let reported = store::ongoing(cx.db, &format!("report:{player}")).ok().flatten();
            if !manual {
                if let Some(report) = reported {
                    self.add_line(cx, report, &card.line, false);
                    self.show(cx, report);
                }
                card.problem = format!("heard:{player}"); // one live Vergil card a player: strikes and words heard alike
                self.deliver(cx, card);
                continue;
            }
            // A moderator's strike goes on the incident's card: the one pressed, the report, or their live card
            card.owner = Owner::People;
            card.decided = true;
            let pressed = cx.db.query_row("SELECT by_member FROM actions WHERE id = (SELECT action FROM strikes WHERE id = ?1)", [id], |r| r.get::<_, Option<String>>(0)).ok().flatten();
            let pressed = pressed.and_then(|m| self.take_expected(cx, &player, &m));
            let number = pressed.or(reported).or_else(|| self.latest_of(cx, &player));
            match number {
                Some(number) => {
                    let written = card.fields.first().map(|(_, v)| format!(": {v}")).unwrap_or_default();
                    self.add_line(cx, number, &format!("{}{written}", card.line), true);
                    self.touched(cx, number);
                    self.show(cx, number);
                    self.upheld(cx, number);
                }
                None => self.deliver(cx, card),
            }
        }
    }

    /// The card a staff member's act on this player belongs to: their live card, or one a person's act on them made in
    /// the last 30 minutes, wherever it's filed (one incident: decided 21 November 2026). Never an appeal or a
    /// Contact thread.
    pub(crate) fn latest_of(&self, cx: &Cx<'_>, player: &str) -> Option<i64> {
        let key = vergil::Book::new(cx.db).player(player).ok().flatten()?.key;
        cx.db
            .query_row(
                "SELECT id FROM tickets WHERE player = ?1 AND COALESCE(problem, '') NOT LIKE 'appeal:%' AND COALESCE(problem, '') NOT LIKE 'contact:%'
                 AND places IS NOT NULL AND (state IN ('open', 'active') OR (owner = 'people' AND kind LIKE 'moderation-%' AND state != 'closed' AND opened >= ?2))
                 ORDER BY id DESC LIMIT 1",
                db::rusqlite::params![key, cx.clock.wall - crate::tickets::SAME_INCIDENT],
                |r| r.get(0),
            )
            .ok()
    }

    /// Something's changed how they stand: each live card on them says so, as its buttons follow that.
    pub(crate) fn of_player(&mut self, cx: &Cx<'_>, player: &str, leaving: Option<i64>) {
        if player.is_empty() {
            return;
        }
        let Some(key) = vergil::Book::new(cx.db).player(player).ok().flatten().map(|p| p.key) else { return };
        let numbers: Vec<i64> = store::tickets_where(cx.db, "t.player = ?1 AND t.state IN ('open', 'active') AND t.places IS NOT NULL", &[&key])
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.id)
            .filter(|n| Some(*n) != leaving)
            .take(10)
            .collect();
        for number in numbers {
            self.show(cx, number);
        }
    }

    /// Vergil's findings (D35), posted as each is made: a card in the staff channel with what's behind it and the chat
    /// before it (the chat after it is added to its ticket as it's in, by Vergil); its ticket kept on the finding, so
    /// its evidence is kept for good (P18). A finding seen since (the window, `!clearfindings`) closes its ticket.
    fn follow_findings(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "findings").unwrap_or(0);
        let fresh: Vec<i64> = cx
            .db
            .prepare("SELECT id FROM findings WHERE id > ?1 ORDER BY id LIMIT ?2")
            .and_then(|mut s| s.query_map(db::rusqlite::params![from, FOLLOW_AT_ONCE], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for id in fresh {
            self.set_pointer(cx, "findings", id);
            if self.settings.mode() != "bot" {
                continue;
            }
            if let Ok(Some(finding)) = vergil::Book::new(cx.db).finding(id)
                && finding.seen.is_none()
            {
                self.post_finding(cx, finding);
            }
        }
        let seen_from = self.pointer(cx, "findings-seen").unwrap_or(0);
        let seen: Vec<(Option<i64>, String, i64)> = cx
            .db
            .prepare("SELECT ticket, COALESCE(seen_by, ''), seen FROM findings WHERE seen IS NOT NULL AND seen > ?1 ORDER BY seen, id LIMIT ?2")
            .and_then(|mut s| s.query_map(db::rusqlite::params![seen_from, FOLLOW_AT_ONCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default();
        for (ticket, by, at) in seen {
            self.set_pointer(cx, "findings-seen", at);
            let Some(ticket) = ticket else { continue };
            if store::ticket(cx.db, ticket).ok().flatten().is_some_and(|t| t.state.live()) {
                let line = say(&self.settings, "findings.seen", &[("who", &clean(if by.is_empty() { "someone" } else { &by }))]);
                self.add_line(cx, ticket, &line, true);
                self.finish(cx, ticket, store::State::Closed);
            }
        }
    }

    /// One finding as a card: whom it's about by their tag, what's behind it, the chat before it, whether it's
    /// unverified and what acting on it did.
    fn post_finding(&mut self, cx: &Cx<'_>, f: vergil::book::FindingRow) {
        let kind = format!("findings-{}", f.kind.replace('_', "-"));
        let server_name = f.server.map(|s| self.server_name(cx, s)).unwrap_or_default();
        // The finding's own words, its players by their tags (as every card names a player)
        let mut what = clean(&f.title);
        for (id, name) in [(&f.by_id, &f.by_name), (&f.player_id, &f.name)] {
            if !id.is_empty() && !name.is_empty() {
                let shown = tagged(&self.name_of(cx, id, name), id, &server_name, "", true);
                what = what.replacen(&clean(name), shown.as_str(), 1);
            }
        }
        let line = say(&self.settings, "findings.found", &[("what", &what), ("number", &f.id.to_string())]);
        let (notice, title) = if f.review { ("hero", "A finding to review") } else { ("citizens", "A highlight") };
        let mut card = Card::new(&kind, line, heading(&self.settings, notice, title), lore::Part::Vergil);
        if let Some(server) = f.server {
            card = card.on(server, &server_name);
        }
        if !f.player_id.is_empty() {
            card = card.about(&f.player_id, &f.name);
        }
        card.fields.push((say(&self.settings, "findings.detail", &[]), crate::clean::cut(&clean(&f.detail), crate::card::MOST_FIELD)));
        let evidence: Value = f.evidence.as_deref().and_then(|e| serde_json::from_str(e).ok()).unwrap_or(Value::Null);
        let lines: Vec<String> = evidence
            .get("lines")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|l| {
                let said = format!("{}: {}", clean(l.get("name").and_then(Value::as_str).unwrap_or("")), clean(l.get("text").and_then(Value::as_str).unwrap_or("")));
                if l.get("at").and_then(Value::as_str) == Some("trigger") { format!("**{said}**") } else { said }
            })
            .collect();
        if !lines.is_empty() {
            // The last lines fit, the newest kept
            let mut kept: Vec<String> = Vec::new();
            let mut room = crate::card::MOST_FIELD;
            for said in lines.iter().rev() {
                if said.len() + 1 > room {
                    break;
                }
                room -= said.len() + 1;
                kept.push(said.clone());
            }
            kept.reverse();
            card.fields.push((say(&self.settings, "findings.before", &[]), kept.join("\n")));
        }
        let gaps: Vec<&str> = [("partial", "Huragok's console had signed in less than 2 minutes before"), ("busy", "more than 20 lines came before it")]
            .iter()
            .filter(|(key, _)| evidence.get(key).and_then(Value::as_bool).unwrap_or(false))
            .map(|(_, words)| *words)
            .collect();
        if !gaps.is_empty() {
            card.fields.push((say(&self.settings, "findings.gaps", &[]), gaps.join("; ")));
        }
        if let Some(why) = f.unverified.as_deref() {
            card.fields.push((say(&self.settings, "findings.unverified", &[]), say(&self.settings, "findings.unverified_why", &[("why", &clean(why))])));
        }
        if let Some(acted) = f.acted.as_deref() {
            card.fields.push((say(&self.settings, "findings.acted", &[]), crate::clean::cut(&clean(acted), crate::card::MOST_FIELD)));
        }
        card.problem = format!("finding:{}", f.id);
        card.owner = if matches!(f.kind.as_str(), "call" | "accusation") { Owner::People } else { Owner::Huragok };
        card.urgent = f.review;
        let Some((channel, public)) = self.wanted(&card) else { return };
        let shape = self.settings.kind(&card.kind).shape.unwrap_or_else(|| crate::settings::shape_of(&channel));
        if shape == Shape::Ticket || (shape == Shape::Log && !card.subject.is_empty()) {
            if let Some(number) = self.open(cx, card, &channel, public) {
                let _ = cx.db.execute("UPDATE findings SET ticket = ?2 WHERE id = ?1", db::rusqlite::params![f.id, number]);
            }
        } else {
            self.deliver(cx, card);
        }
    }

    /// The tickets Vergil opened (a word or a name of a list that only reports), posted; and lines added to any
    /// ticket by anyone shown.
    fn follow_tickets(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "tickets").unwrap_or(0);
        let fresh = store::tickets_where(cx.db, "t.id > ?1", &[&from]).unwrap_or_default();
        let mut shown = std::collections::HashSet::new();
        for ticket in fresh {
            self.set_pointer(cx, "tickets", ticket.id);
            shown.insert(ticket.id); // a new card has its lines already: no edit of it
            if ticket.places.is_none() && self.settings.mode() == "bot" {
                self.adopt(cx, ticket);
            }
        }
        let lines_from = self.pointer(cx, "lines").unwrap_or(0);
        let touched: Vec<(i64, i64)> = cx
            .db
            .prepare("SELECT rowid, ticket FROM ticket_lines WHERE rowid > ?1 ORDER BY rowid LIMIT 500")
            .and_then(|mut s| s.query_map([lines_from], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        for (rowid, ticket) in touched {
            self.set_pointer(cx, "lines", rowid);
            if shown.insert(ticket) {
                self.show(cx, ticket); // keyed: a burst is one edit
            }
        }
    }

    /// A ticket Vergil opened, as a card: its words from what Vergil kept, then posted where its kind goes.
    fn adopt(&mut self, cx: &Cx<'_>, ticket: store::Ticket) {
        let kept = ticket.card.clone();
        let text = |key: &str| kept.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let server_name = ticket.server.map(|s| self.server_name(cx, s)).unwrap_or_default();
        let name = if ticket.player_name.is_empty() { text("name") } else { ticket.player_name.clone() };
        let player = if ticket.player.is_empty() { text("player") } else { ticket.player.clone() };
        let shown = tagged(&self.name_of(cx, &player, &name), &player, &server_name, "", true);
        let (line, title, notice) = match ticket.kind.as_str() {
            "vergil-name-asked" => (say(&self.settings, "vergil.name_asked", &[("player", shown.as_str()), ("rule", &clean(&text("rule")))]), "A name to decide", "citizens"),
            _ => (say(&self.settings, "vergil.heard", &[("player", shown.as_str()), ("rule", &clean(&text("rule")))]), "For the staff", "hero"),
        };
        let mut card = Card::new(&ticket.kind, line, heading(&self.settings, notice, title), lore::Part::Vergil).about(&player, &name);
        if let Some(s) = ticket.server {
            card = card.on(s, &server_name);
        }
        let evidence = text("evidence");
        if !evidence.is_empty() {
            card.fields.push((say(&self.settings, "vergil.said", &[]), crate::clean::cut(&clean(&evidence), crate::card::MOST_FIELD)));
        }
        if ticket.kind == "vergil-name-asked" {
            card.owner = Owner::People;
        }
        let Some((channel, public)) = self.wanted(&card) else { return };
        let line = self.settings.kind(&card.kind);
        let shape = line.shape.unwrap_or_else(|| crate::settings::shape_of(&channel));
        let channel_id = self.channel_id(&channel);
        if channel_id.is_empty() || self.reads_by_everyone(&channel, public) {
            return;
        }
        let state = if shape == Shape::Ticket || ticket.kind == "vergil-name-asked" { store::State::Open } else { store::State::Filed };
        let places = store::Places {
            open_in: channel.clone(),
            log_in: if shape == Shape::Log { channel.clone() } else { card.owner_log() },
            place: channel.clone(),
            channel: channel_id,
            ..store::Places::default()
        };
        let mut stored = card.kept();
        stored["rule"] = json!(text("rule"));
        let _ = store::set_card(cx.db, ticket.id, &stored);
        let _ = store::set_state(cx.db, ticket.id, state);
        let _ = store::set_places(cx.db, ticket.id, &places);
        let _ = cx.db.execute("UPDATE tickets SET owner = ?2 WHERE id = ?1", db::rusqlite::params![ticket.id, card.owner.word()]);
        self.post_again(cx, ticket.id);
    }

    fn follow_requests(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "requests").unwrap_or(0);
        type Row = (i64, i64, Option<i64>, String, String, String, Option<String>, Option<String>, Option<String>);
        let fresh: Vec<Row> = cx
            .db
            .prepare(
                "SELECT r.id, COALESCE(r.slot, r.id), r.server, r.by_name, r.command, COALESCE(r.target_name, ''), p.player_id, r.words, r.needs
                 FROM requests r LEFT JOIN players p ON p.id = r.target WHERE r.id > ?1 ORDER BY r.id LIMIT ?2",
            )
            .and_then(|mut s| s.query_map(db::rusqlite::params![from, FOLLOW_AT_ONCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))?.collect())
            .unwrap_or_default();
        for (id, slot, server, by, command, target_name, target, words, needs) in fresh {
            self.set_pointer(cx, "requests", id);
            if self.settings.mode() != "bot" {
                continue;
            }
            let words: Vec<String> = words.and_then(|w| serde_json::from_str(&w).ok()).unwrap_or_default();
            let what = format!("!{command} {target_name} {}", words.join(" ")).trim().to_owned();
            let key = if needs.is_some() { "requests.ban_asked" } else { "requests.asked" };
            let line = say(&self.settings, key, &[("by", &clean(&by)), ("what", &clean(&what)), ("slot", &slot.to_string())]);
            let mut card = Card::new("requests-asked", line, heading(&self.settings, "citizens", "A request"), lore::Part::Vergil)
                .about(target.as_deref().unwrap_or(""), &target_name);
            if let Some(s) = server {
                let n = self.server_name(cx, s);
                card = card.on(s, &n);
            }
            card.owner = Owner::People;
            card.problem = format!("request:{id}");
            self.deliver(cx, card);
        }
        let decided_from = self.pointer(cx, "decided").unwrap_or(0);
        type Decided = (i64, i64, String, String, Option<String>, Option<String>, Option<String>, i64);
        let decided: Vec<Decided> = cx
            .db
            .prepare(
                "SELECT id, COALESCE(slot, id), status, COALESCE(decided_by, ''), why, ran, outcome, decided FROM requests
                 WHERE decided IS NOT NULL AND decided > ?1 ORDER BY decided, id LIMIT ?2",
            )
            .and_then(|mut s| s.query_map(db::rusqlite::params![decided_from, FOLLOW_AT_ONCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?.collect())
            .unwrap_or_default();
        for (id, slot, status, by, why, ran, outcome, at) in decided {
            self.set_pointer(cx, "decided", at);
            self.request_decided(cx, id, slot, &status, &by, why.as_deref().unwrap_or(""), ran.as_deref().unwrap_or(""), outcome.as_deref().unwrap_or(""));
        }
    }

    /// A probationary moderator's request decided, here or in game: on its card, which is finished; on the card they
    /// asked from; and to them by DM, if they asked from Discord.
    #[allow(clippy::too_many_arguments)] // what a decision says
    fn request_decided(&mut self, cx: &Cx<'_>, id: i64, slot: i64, status: &str, by: &str, why: &str, ran: &str, outcome: &str) {
        let said = if status == "confirmed" {
            say(&self.settings, "ticket.confirmed", &[("who", &clean(by)), ("what", &clean(ran))])
        } else {
            say(&self.settings, "ticket.denied", &[("who", &clean(by)), ("why", &if why.is_empty() { String::new() } else { format!(": {}", clean(why)) })])
        };
        if let Ok(Some(number)) = store::ongoing(cx.db, &format!("request:{id}")) {
            self.add_line(cx, number, &said, true);
            self.finish(cx, number, store::State::Closed);
        }
        let key = format!("request-from:{id}");
        if let Ok(Some((_, Some(value), _))) = store::post(cx.db, &key) {
            let value: Value = serde_json::from_str(&value).unwrap_or(Value::Null);
            if let Some(origin) = value.get("ticket").and_then(Value::as_i64) {
                let line = say(&self.settings, "ticket.request_outcome", &[("number", &slot.to_string()), ("what", &said)]);
                self.add_line(cx, origin, &line, false);
                self.show(cx, origin);
            }
            if let Some(member) = value.get("member").and_then(Value::as_str) {
                let text = say(&self.settings, "ticket.request_told", &[("number", &slot.to_string()), ("what", if outcome.is_empty() { &said } else { outcome })]);
                self.dm(cx, member, json!({"content": crate::clean::cut(&text, 1900), "allowed_mentions": {"parse": []}}), "telling someone how their request went", None);
            }
            let _ = store::forget_post(cx.db, &key); // X5: kept only until it's decided
        }
    }

    /// A direct message: Discord's way is a channel with them first. They may not take DMs from here.
    pub(crate) fn dm(&mut self, cx: &Cx<'_>, member: &str, body: Value, what: &str, ticket: Option<i64>) {
        let call = Call::new(Method::Post, "users/@me/channels", Some(json!({"recipient_id": member})));
        let then = Then::DmChannel { body, what: what.to_owned(), then: Box::new(Then::Dm { ticket }) };
        self.put(cx, Queued::new(call, Priority::Answer, "dm", what, then));
    }

    fn follow_names(&mut self, cx: &Cx<'_>) {
        let from = self.pointer(cx, "names").unwrap_or(0);
        let rows: Vec<(i64, String, String)> = cx
            .db
            .prepare("SELECT id, name, COALESCE(by_name, '') FROM banned_names WHERE id > ?1 ORDER BY id LIMIT ?2")
            .and_then(|mut s| s.query_map(db::rusqlite::params![from, FOLLOW_AT_ONCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default();
        for (id, name, by) in rows {
            self.set_pointer(cx, "names", id);
            if self.settings.mode() != "bot" {
                continue;
            }
            // A name Vergil asked about, banned however it was: its card is done
            let folded = vergil::text::plain_name(&name);
            if let Ok(Some(number)) = store::ongoing(cx.db, &format!("name:{folded}")) {
                let line = say(&self.settings, "ticket.name_banned", &[("who", &clean(&by))]);
                self.add_line(cx, number, &line, true);
                self.finish(cx, number, store::State::Closed);
            }
            let line = say(&self.settings, "vergil.name_banned", &[("by", &clean(&by)), ("name", &format!("`{}`", clean(&name)))]);
            let mut card = Card::new("vergil-name-ban", line, heading(&self.settings, "citizens", "Name ban"), lore::Part::Vergil);
            card.reach = Reach::Every;
            card.owner = Owner::People;
            self.deliver(cx, card);
        }
    }

    // ---- the servers' news ------------------------------------------------------------------------------------

    /// The servers' news.
    pub fn happened(&mut self, cx: &Cx<'_>, what: Happened) {
        match what {
            Happened::Server { server, name, data } => self.server_news(cx, server, &name, &data),
            Happened::Console { server, name, data } => self.console_news(cx, server, &name, &data),
            Happened::Started { version } => {
                // An update that's worked: its alert, if one was open, is over
                for ticket in store::tickets_where(cx.db, "t.problem = 'update' AND t.state IN ('open', 'active')", &[]).unwrap_or_default() {
                    self.finish(cx, ticket.id, store::State::Closed);
                }
                // Said once the bot's in its Discord: Huragok starts before the bot has signed in
                if self.phase == crate::bot::Phase::Online {
                    self.say_started(cx, &version);
                } else {
                    self.started = Some((version, cx.clock.mono));
                }
            }
            Happened::Huragok { name, data } => self.huragok_news(cx, &name, &data),
        }
        self.poll(cx.clock.mono);
    }

    /// Huragok's own updates (D25): a new version out (said once a version), one that couldn't be installed (one card
    /// however many tries: it closes when an update works), one put back because it didn't start.
    fn huragok_news(&mut self, cx: &Cx<'_>, name: &str, data: &Value) {
        let text = |key: &str| data.get(key).and_then(Value::as_str).map(clean).unwrap_or_default();
        match name {
            "update.available" => {
                let how = if data.get("auto").and_then(Value::as_bool) == Some(true) { "alert.update_installs_itself" } else { "alert.update_how" };
                let beta = if data.get("beta").and_then(Value::as_bool) == Some(true) { " (a beta)" } else { "" };
                let mut line = say(&self.settings, "alert.update_available", &[("version", &text("version")), ("beta", beta), ("page", &text("page"))]);
                line.push(' ');
                line.push_str(&say(&self.settings, how, &[]));
                let card = Card::new("alerts-update-available", line, heading(&self.settings, "taxes", "Update available"), lore::Part::Huragok);
                self.deliver(cx, card);
            }
            "update.failed" => {
                let line = say(&self.settings, "alert.update_failed", &[("version", &text("version")), ("why", &crate::clean::cut(&text("why"), 1000))]);
                let mut card = Card::new("alerts-update-failed", line, heading(&self.settings, "emergency", "Update failed"), lore::Part::Huragok);
                card.problem = "update".into(); // one card however many tries; an update that works closes it
                card.urgent = true;
                self.deliver(cx, card);
            }
            "update.put_back" => {
                let values = [("version", text("version")), ("back", text("back")), ("why", crate::clean::cut(&text("why"), 1000))];
                let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let line = say(&self.settings, "alert.update_put_back", &values);
                let mut card = Card::new("alerts-update-put-back", line, heading(&self.settings, "emergency", "Update put back"), lore::Part::Huragok);
                card.urgent = true;
                self.deliver(cx, card);
            }
            _ => {}
        }
    }

    /// "Huragok is running".
    pub(crate) fn say_started(&mut self, cx: &Cx<'_>, version: &str) {
        let line = say(&self.settings, "alert.huragok_started", &[("version", &clean(version))]);
        let card = Card::new("alerts-huragok-started", line, heading(&self.settings, "dust", "Huragok started"), lore::Part::Huragok);
        self.deliver(cx, card);
    }

    fn server_news(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Value) {
        let text = |key: &str| data.get(key).map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }).unwrap_or_default();
        let server_name = self.server_name(cx, server);
        let alert = |kind: &str, key: &str, values: &[(&str, &str)], notice: &str, title: &str, settings: &crate::settings::Settings| {
            let line = say(settings, key, values);
            let mut card = Card::new(&format!("alerts-{kind}"), line, heading(settings, notice, title), lore::Part::Superintendent).on(server, &server_name);
            card.urgent = true;
            card
        };
        if matches!(name, "server.crashed" | "server.game_crashed" | "server.hung" | "server.faulted" | "server.start_failed") {
            // "Come and fill it", about a server that's down, isn't so any more
            self.news_of_kinds_over(cx, server, &["seeding-wanted"]);
        }
        match name {
            "server.starting" => {
                let grace = self.settings.feed("alerts").get("grace_seconds").and_then(Value::as_f64).unwrap_or(120.0) as i64;
                let _ = store::set_cooldown(cx.db, &format!("grace:{server}"), Some(cx.clock.wall + grace));
            }
            "server.crashed" => {
                let card = alert("crashed", "alert.crashed", &[("why", &clean(&text("why")))], "emergency", "Crashed", &self.settings);
                self.alert(cx, card);
                self.feed_line(cx, server, "server", &say(&self.settings, "alert.crashed", &[("why", &clean(&text("why")))]));
            }
            "server.game_crashed" => {
                // A 0.10 game crash, the program starting its game again by itself (decided 4 December 2026): the crash
                // alert's card (its channel, colour and ping), one problem ticket a server with Huragok's own crashes,
                // and a repeat window of its own, so a game crashing again and again is said once a window and never
                // holds back a crash of the server itself
                let key = format!("alert:game-crashed:{server}");
                if store::cooldown(cx.db, &key, cx.clock.wall).ok().flatten().is_some() {
                    return; // said lately: through a restart too
                }
                let repeat = (self.settings.feed("alerts").get("repeat_minutes").and_then(Value::as_f64).unwrap_or(30.0) * 60.0) as i64;
                let dropped = match data.get("dropped").and_then(Value::as_u64) {
                    Some(0) => "; nobody was on".to_owned(),
                    Some(1) => "; 1 player dropped".to_owned(),
                    Some(n) => format!("; {n} players dropped"),
                    None => String::new(),
                };
                let fault = text("fault");
                let fault = if fault.is_empty() { String::new() } else { format!(" Its log: {}.", crate::clean::cut(&clean(&fault), 600)) };
                let values = [("class", clean(&text("class"))), ("why", crate::clean::cut(&clean(&text("why")), 800)), ("dropped", dropped), ("fault", fault)];
                let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let mut card = alert("crashed", "alert.game_crashed", &values, "emergency", "Game crashed", &self.settings);
                card.problem = format!("server:{server}");
                let _ = store::set_cooldown(cx.db, &key, Some(cx.clock.wall + repeat.max(1)));
                self.feed_line(cx, server, "server", &card.line);
                self.deliver(cx, card);
            }
            "server.game_back" => self.problem_kinds_over(cx, server, &["alerts-crashed"], "alert.game_back"),
            "server.faulted" => {
                let mut card = alert("faulted", "alert.faulted", &[("why", &clean(&text("reason")))], "emergency", "Faulted", &self.settings);
                if let Some(at) = data.get("retry_at").and_then(Value::as_i64) {
                    card.line.push(' ');
                    card.line.push_str(&say(&self.settings, "alert.tries_again", &[("when", &format!("<t:{at}:R>"))]));
                }
                self.alert(cx, card);
            }
            "server.start_failed" => {
                let card = alert("start-failed", "alert.start_failed", &[("why", &clean(&text("why")))], "emergency", "Start failed", &self.settings);
                self.alert(cx, card);
            }
            "server.hung" => {
                let card = alert("hung", "alert.hung", &[], "emergency", "Hung", &self.settings);
                self.alert(cx, card);
            }
            "server.check_failed" => {
                // The Superintendent's alert (D41, P1): a restart refused by `dedicated check`, or as it couldn't start
                // again (its program missing; `why` says which), the server left running; one that wasn't working is
                // stopped instead, and stays stopped until that's put right (decided 22 December 2026)
                let why = crate::clean::cut(&clean(&text("why")), 1000);
                let stopped = data.get("stopped").and_then(Value::as_bool) == Some(true);
                let (key, title) = if stopped { ("alert.check_failed_stopped", "Stopped") } else { ("alert.check_failed", "Not restarted") };
                let card = alert("check-failed", key, &[("reason", &clean(&text("reason"))), ("why", &why)], "emergency", title, &self.settings);
                self.alert(cx, card);
            }
            "server.restart_loop" => {
                let card = alert("restart-loop", "alert.restart_loop", &[("count", &text("count"))], "emergency", "Restarted again and again", &self.settings);
                self.alert(cx, card);
            }
            "server.restart_loop_over" => self.problem_kinds_over(cx, server, &["alerts-restart-loop"], "alert.calmed"),
            "rcon.auth_failed" => {
                // One card while its console won't take Huragok, however many times it's refused: over once it signs in
                let mut card = alert("rcon-sign-in", "alert.rcon_sign_in", &[("why", &clean(&text("why")))], "emergency", "Can't sign in", &self.settings);
                card.problem = format!("rcon:{server}");
                self.deliver(cx, card);
            }
            "warning.raised" => {
                // A warning from Huragok's catalogue whose rule says the staff hear of it: only what the host must act
                // on (a file the server refuses, a game skipped, an update waiting), said once as it's raised, with
                // what to do about it. One only for the window says nothing here
                if data.get("discord").and_then(Value::as_bool) == Some(true) {
                    let kind = Some(text("kind")).filter(|k| matches!(k.as_str(), "refused" | "seen" | "check" | "info")).unwrap_or_else(|| "info".to_owned());
                    let (notice, title) = match kind.as_str() {
                        "refused" => ("emergency", "Refused"),
                        "seen" => ("construction", "Seen while running"),
                        "check" => ("construction", "To check"),
                        _ => ("citizens", "For your information"),
                    };
                    let said = crate::clean::cut(&clean(&text("text")), 1000);
                    let fix = crate::clean::cut(&clean(&text("fix")), 1000);
                    let fix = if fix.is_empty() { fix } else { format!(" {fix}") };
                    let mut card = alert(&format!("warning-{kind}"), "alert.warning", &[("text", &said), ("fix", &fix)], notice, title, &self.settings);
                    card.part = lore::Part::Huragok;
                    card.urgent = kind == "refused";
                    self.deliver(cx, card);
                }
            }
            "rcon.connected" => {
                for ticket in store::tickets_where(cx.db, "t.problem = ?1 AND t.state IN ('open', 'active')", &[&format!("rcon:{server}")]).unwrap_or_default() {
                    let line = say(&self.settings, "alert.signed_in", &[]);
                    self.add_line(cx, ticket.id, &line, true);
                    self.finish(cx, ticket.id, store::State::Closed);
                }
            }
            "watchdog.health" => {
                let (level, previous) = (text("level"), text("previous"));
                if level == "healthy" {
                    self.problem_kinds_over(cx, server, &["alerts-slow", "alerts-watchdog-restart"], "alert.healthy_again");
                    for kind in SLOW_KINDS {
                        let _ = store::set_cooldown(cx.db, &format!("alert:{kind}:{server}"), None);
                    }
                } else if level != previous {
                    let reasons: Vec<String> = data.get("reasons").and_then(Value::as_array).map(|r| r.iter().filter_map(Value::as_str).map(clean).collect()).unwrap_or_default();
                    let kind = if matches!(level.as_str(), "critical" | "restart") { "watchdog-restart" } else { "slow" };
                    let card = alert(kind, "alert.health", &[("level", &clean(&level)), ("reasons", &reasons.join("; "))], "emergency", "Watchdog", &self.settings);
                    self.alert(cx, card);
                }
            }
            "server.ready" | "server.adopted" | "server.restarted" | "server.recovered" => {
                self.news_over(cx, server);
                self.recovered(cx, server);
                if name == "server.recovered" {
                    return;
                }
                let (kind, line) = match name {
                    "server.ready" => ("servers-started", say(&self.settings, "server.started", &[])),
                    "server.adopted" => ("servers-adopted", say(&self.settings, "server.adopted", &[])),
                    _ => {
                        let reason = text("reason");
                        ("servers-restarted", say(&self.settings, "server.restarted", &[("reason", &if reason.is_empty() { String::new() } else { format!(" ({})", clean(&reason)) })]))
                    }
                };
                self.feed_line(cx, server, "server", &line);
                let title = kind.trim_start_matches("servers-");
                let card = Card::new(kind, line, heading(&self.settings, "dust", &format!("{}{}", title[..1].to_uppercase(), &title[1..])), lore::Part::Superintendent).on(server, &server_name);
                self.deliver(cx, card);
            }
            "server.stopped" => {
                self.news_over(cx, server);
                let by = text("by");
                if !by.is_empty() || data.get("manual").and_then(Value::as_bool).unwrap_or(false) {
                    // Stopped for the night: what was wrong with it isn't wrong now
                    let who = if by.is_empty() { "someone".to_owned() } else { clean(&by) };
                    for ticket in self.problem_tickets(cx, server) {
                        let line = say(&self.settings, "alert.stopped_by", &[("who", &who)]);
                        self.add_line(cx, ticket, &line, true);
                        self.finish(cx, ticket, store::State::Closed);
                    }
                    self.clear_repeats(cx, server);
                }
                let line = say(&self.settings, "server.stopped", &[]);
                self.feed_line(cx, server, "server", &line);
                let card = Card::new("servers-stopped", line, heading(&self.settings, "dust", "Stopped"), lore::Part::Superintendent).on(server, &server_name);
                self.deliver(cx, card);
            }
            "server.restart_planned" => {
                let when = match text("when").as_str() {
                    "after game" | "after_game" => "after this game".to_owned(),
                    "when empty" | "when_empty" => "once everyone has left".to_owned(),
                    other => clean(other),
                };
                let reason = text("reason");
                let line = say(&self.settings, "server.restart_planned", &[("when", &when), ("reason", &if reason.is_empty() { String::new() } else { format!(": {}", clean(&reason)) })]);
                let card = Card::new("servers-restart-planned", line, heading(&self.settings, "construction", "Restart planned"), lore::Part::Superintendent).on(server, &server_name);
                self.deliver(cx, card);
            }
            "server.countdown" => {
                let seconds = data.get("seconds").and_then(Value::as_i64).unwrap_or(0);
                let when = if seconds > 0 { format!("<t:{}:R>", cx.clock.wall + seconds) } else { say(&self.settings, "server.now", &[]) };
                let reason = text("reason");
                let line = say(&self.settings, "server.countdown", &[("reason", &if reason.is_empty() { "A restart".to_owned() } else { clean(&reason) }), ("when", &when)]);
                self.feed_line(cx, server, "server", &line);
                let card = Card::new("servers-countdown", line, heading(&self.settings, "construction", "Countdown"), lore::Part::Superintendent).on(server, &server_name);
                self.deliver(cx, card);
            }
            "server.countdown_cancelled" | "server.plan_cancelled" => self.news_over(cx, server),
            _ => {}
        }
    }

    /// An alert: a ticket a problem, added to at most once a repeat window (kept in `cooldowns`, so a restart
    /// doesn't post it again), performance alerts held back during the grace after a start.
    fn alert(&mut self, cx: &Cx<'_>, mut card: Card) {
        let Some((server, _)) = card.server.clone() else {
            self.deliver(cx, card);
            return;
        };
        let kind = card.kind.trim_start_matches("alerts-").to_owned();
        if SLOW_KINDS.contains(&kind.as_str()) && store::cooldown(cx.db, &format!("grace:{server}"), cx.clock.wall).ok().flatten().is_some() {
            return;
        }
        let key = format!("alert:{kind}:{server}");
        if store::cooldown(cx.db, &key, cx.clock.wall).ok().flatten().is_some() {
            return; // said lately: through a restart too
        }
        let repeat = (self.settings.feed("alerts").get("repeat_minutes").and_then(Value::as_f64).unwrap_or(30.0) * 60.0) as i64;
        if PROBLEM_KINDS.contains(&kind.as_str()) {
            card.problem = format!("server:{server}");
        }
        let _ = store::set_cooldown(cx.db, &key, Some(cx.clock.wall + repeat.max(1)));
        self.deliver(cx, card);
    }

    fn problem_tickets(&self, cx: &Cx<'_>, server: i64) -> Vec<i64> {
        store::tickets_where(cx.db, "t.problem = ?1 AND t.state IN ('open', 'active')", &[&format!("server:{server}")]).unwrap_or_default().into_iter().map(|t| t.id).collect()
    }

    fn clear_repeats(&self, cx: &Cx<'_>, server: i64) {
        for kind in PROBLEM_KINDS {
            let _ = store::set_cooldown(cx.db, &format!("alert:{kind}:{server}"), None);
        }
    }

    /// The server's back: its open problems are over, and say for how long.
    fn recovered(&mut self, cx: &Cx<'_>, server: i64) {
        let tickets = store::tickets_where(cx.db, "t.problem = ?1 AND t.state IN ('open', 'active') AND t.kind NOT IN ('alerts-restart-loop')", &[&format!("server:{server}")]).unwrap_or_default();
        for ticket in &tickets {
            let minutes = minutes_words(cx.clock.wall - ticket.opened);
            let line = say(&self.settings, "alert.recovered", &[("minutes", &minutes)]);
            self.add_line(cx, ticket.id, &line, true);
            self.finish(cx, ticket.id, store::State::Closed);
        }
        // (a game crash's window stays: a game crashing again and again is said once a window, its server up or not)
        for kind in ["crashed", "faulted", "hung", "start-failed"] {
            let _ = store::set_cooldown(cx.db, &format!("alert:{kind}:{server}"), None);
        }
    }

    fn problem_kinds_over(&mut self, cx: &Cx<'_>, server: i64, kinds: &[&str], key: &str) {
        for ticket in store::tickets_where(cx.db, "t.problem = ?1 AND t.state IN ('open', 'active')", &[&format!("server:{server}")]).unwrap_or_default() {
            if kinds.contains(&ticket.kind.as_str()) {
                let line = say(&self.settings, key, &[]);
                self.add_line(cx, ticket.id, &line, true);
                self.finish(cx, ticket.id, store::State::Closed);
            }
        }
        for kind in kinds {
            let _ = store::set_cooldown(cx.db, &format!("alert:{}:{server}", kind.trim_start_matches("alerts-")), None);
        }
    }

    /// What was said in `info` about this server that isn't so any more goes, rather than stay until its time's up.
    fn news_over(&mut self, cx: &Cx<'_>, server: i64) {
        self.news_of_kinds_over(cx, server, &["servers-restart-planned", "servers-countdown", "seeding-wanted"]);
    }

    /// The same, for these kinds of news alone: a server that's crashed or hung takes "come and fill it" with it.
    fn news_of_kinds_over(&mut self, cx: &Cx<'_>, server: i64, kinds: &[&str]) {
        for kind in kinds {
            let key = format!("news:{kind}:{server}");
            if let Ok(Some((Some(message), Some(channel), _))) = store::post(cx.db, &key) {
                let _ = store::tidy_later(cx.db, &channel, &message, cx.clock.wall, "news that's over");
                let _ = store::forget_post(cx.db, &key);
            }
        }
    }

    fn console_news(&mut self, cx: &Cx<'_>, server: i64, name: &str, data: &Value) {
        let text = |key: &str| data.get(key).map(crate::model::id_of).unwrap_or_default();
        match name {
            "chat" => {
                // Calls for staff in chat are Vergil's findings now: the bot's keyword calls are retired (2026-12-03)
                let (who, said, channel) = (text("name"), text("text"), text("channel"));
                let team = if channel == "team" { " (team)" } else { "" };
                self.feed_line(cx, server, "chat", &format!("**{}**{team}: {}", clean(&vergil::tag::shown_name(&who)), clean(&said)));
            }
            "join" => {
                let (id, who) = (text("id").to_lowercase(), text("name"));
                if id.is_empty() {
                    return;
                }
                let before = vergil::Book::new(cx.db).player(&id).ok().flatten();
                let joined = json!({"id": id, "name": who, "last_seen": before.as_ref().map(|p| p.last_seen), "visits": before.as_ref().map(|p| p.visits), "was": before.as_ref().map(|p| p.name.clone())});
                if who.is_empty() {
                    self.unnamed.insert((server, id), (joined, cx.clock.mono));
                } else {
                    self.joined(cx, server, &joined, false);
                }
            }
            "refused" => {
                // Turned away at the door (a ban, the queue, a gate): the joins feed says who and why
                let (id, who, reason) = (text("id").to_lowercase(), text("name"), text("reason"));
                let server_name = self.server_name(cx, server);
                let name = self.name_of(cx, &id, &who);
                let line = say(&self.settings, "join.refused", &[("player", tagged(&name, &id, &server_name, "", true).as_str()), ("reason", &if reason.is_empty() { "no reason given".to_owned() } else { clean(&reason) })]);
                let mut card = Card::new("joins-refused", line, heading(&self.settings, "welcome", "Joins"), lore::Part::Superintendent).on(server, &server_name);
                card.merge = true;
                self.deliver(cx, card);
            }
            "kick" | "ban" if text("by").to_lowercase().contains("anti") => {
                // The server's own anti-cheat acting: staff keep an eye out
                if self.settings.feed_on("watch") {
                    let (id, who) = (text("id").to_lowercase(), text("name"));
                    let server_name = self.server_name(cx, server);
                    let name = self.name_of(cx, &id, &who);
                    let line = say(&self.settings, "watch.anti_cheat", &[("player", tagged(&name, &id, &server_name, "", true).as_str()), ("what", &clean(&text("reason")))]);
                    let mut card = Card::new("watch-anti-cheat", line, heading(&self.settings, "hero", "Keep an eye out"), lore::Part::Vergil).on(server, &server_name).about(&id, &name);
                    card.problem = format!("watch:anti-cheat:{id}");
                    self.deliver(cx, card);
                }
            }
            "leave" => {
                let (id, who) = (text("id").to_lowercase(), text("name"));
                if let Some((waited, _)) = self.unnamed.remove(&(server, id.clone())) {
                    let mut waited = waited;
                    let name = if who.is_empty() { self.name_of(cx, &id, "") } else { who.clone() };
                    waited["name"] = json!(name);
                    self.joined(cx, server, &waited, true);
                }
                let name = if who.is_empty() { self.name_of(cx, &id, "") } else { who };
                let server_name = self.server_name(cx, server);
                let line = say(&self.settings, "join.left", &[("player", tagged(&name, &id, &server_name, "", true).as_str())]);
                self.feed_line(cx, server, "joins", &format!("← {}", tagged(&name, &id, "", "", false)));
                let mut card = Card::new("joins-left", line, heading(&self.settings, "welcome", "Joins"), lore::Part::Superintendent).on(server, &server_name);
                card.merge = true;
                self.deliver(cx, card);
            }
            "vote" => {
                let state = text("state");
                if !matches!(state.as_str(), "called" | "passed" | "failed" | "cancelled") {
                    return;
                }
                let by = text("caller");
                let line = say(&self.settings, &format!("vote.{state}"), &[("subject", &clean(&text("subject"))), ("by", &clean(if by.is_empty() { "someone" } else { &by }))]);
                self.feed_line(cx, server, "votes", &line);
                let server_name = self.server_name(cx, server);
                let card = Card::new(&format!("votes-{state}"), line, heading(&self.settings, "citizens", &format!("Vote {state}")), lore::Part::Vergil).on(server, &server_name);
                self.deliver(cx, card);
            }
            "phase" => {
                let phase = text("phase");
                let what = [text("map"), text("mode")].into_iter().filter(|p| !p.is_empty()).map(|p| clean(&p)).collect::<Vec<_>>().join(" · ");
                // Its feed marks the game where the window does: its console reader is unverified (D31)
                let marked = self.servers.get(&server).map_or("", crate::status::unverified_game);
                match phase.as_str() {
                    "playing" => {
                        self.games.insert(server, cx.clock.wall);
                        self.sides_looked.remove(&server); // Sides: looked at again at once
                        self.notify_game(cx, server, &text("mode"));
                        self.feed_line(cx, server, "games", &format!("▶ {}{marked}", if what.is_empty() { "A game started".to_owned() } else { format!("{what} started") }));
                        // The games feed: a game on, when enough are playing (feed.games.min_players)
                        let players = self.servers.get(&server).map_or(0, |s| s.players.len());
                        if players as i64 >= self.games_min_players() {
                            let shown = if what.is_empty() { "A game".to_owned() } else { what.clone() };
                            let line = say(&self.settings, "game.started", &[("what", &shown), ("players", &players.to_string())]);
                            let name = self.server_name(cx, server);
                            let card = Card::new("games-started", line, heading(&self.settings, "last train", "Game on"), lore::Part::Superintendent).on(server, &name);
                            self.deliver(cx, card);
                        }
                    }
                    "finished" | "postgame" => {
                        // A finish with no start seen is the next game's, never a game of its own
                        self.side_moves.remove(&server);
                        if let Some(began) = self.games.remove(&server) {
                            self.feed_line(cx, server, "games", &format!("■ {} after {}{marked}", if what.is_empty() { "The game ended".to_owned() } else { format!("{what} ended") }, minutes_words(cx.clock.wall - began)));
                            let players = self.servers.get(&server).map_or(0, |s| s.players.len());
                            if players as i64 >= self.games_min_players() {
                                let shown = if what.is_empty() { "A game".to_owned() } else { what.clone() };
                                let line = say(&self.settings, "game.ended", &[("what", &shown), ("players", &players.to_string()), ("minutes", &minutes_words(cx.clock.wall - began))]);
                                let name = self.server_name(cx, server);
                                let card = Card::new("games-ended", line, heading(&self.settings, "come again", "Game over"), lore::Part::Superintendent).on(server, &name);
                                self.deliver(cx, card);
                            }
                        }
                    }
                    "lobby" | "voting" => self.feed_line(cx, server, "games", &format!("… {}", clean(&phase))),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// The fewest playing for a game to be news (`feed.games.min_players`, 2).
    pub(crate) fn games_min_players(&self) -> i64 {
        self.settings.feed("games").get("min_players").and_then(Value::as_i64).unwrap_or(2)
    }

    /// Joins with no name yet (0.10), named once the roster has it, or gone with what's known after a minute.
    pub(crate) fn flush_unnamed(&mut self, cx: &Cx<'_>) {
        let waiting: Vec<((i64, String), Value, Instant)> = self.unnamed.iter().map(|(k, (v, at))| (k.clone(), v.clone(), *at)).collect();
        for ((server, id), mut joined, at) in waiting {
            let name = self.servers.get(&server).and_then(|s| s.players.iter().find(|p| p.id == id)).map(|p| p.name.clone()).filter(|n| !n.is_empty());
            if name.is_none() && cx.clock.mono.duration_since(at) < NAME_WAIT {
                continue;
            }
            self.unnamed.remove(&(server, id.clone()));
            joined["name"] = json!(name.unwrap_or_else(|| self.name_of(cx, &id, "")));
            self.joined(cx, server, &joined, false);
        }
    }

    /// A join's cards, its name known: the joins feed's, then the watch list's.
    fn joined(&mut self, cx: &Cx<'_>, server: i64, joined: &Value, gone: bool) {
        let id = joined.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
        let name = joined.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
        let server_name = self.server_name(cx, server);
        let shown = tagged(&name, &id, &server_name, "", true);
        let last_seen = joined.get("last_seen").and_then(Value::as_i64);
        self.feed_line(cx, server, "joins", &format!("→ {}", tagged(&name, &id, "", "", false)));
        let days = self.settings.number("feed.joins.returning_days").max(1.0);
        let (kind, key) = match last_seen {
            None => ("joins-first", "join.first"),
            Some(seen) if (cx.clock.wall - seen) as f64 >= days * 86_400.0 => ("joins-back", "join.back"),
            Some(_) => ("joins-joined", "join.joined"),
        };
        let line = say(&self.settings, key, &[("player", shown.as_str())]);
        let mut card = Card::new(kind, line, heading(&self.settings, "welcome", "Joins"), lore::Part::Superintendent).on(server, &server_name);
        card.merge = true;
        self.deliver(cx, card);
        // Known under another name before: said once, as the name's new
        let was = joined.get("was").and_then(Value::as_str).unwrap_or("").to_owned();
        if !was.is_empty() && !name.is_empty() && !was.eq_ignore_ascii_case(&name) {
            let line = say(&self.settings, "join.new_name", &[("player", shown.as_str()), ("was", &clean(&was))]);
            let mut card = Card::new("joins-new-name", line, heading(&self.settings, "welcome", "Joins"), lore::Part::Superintendent).on(server, &server_name);
            card.merge = true;
            self.deliver(cx, card);
        }
        if !self.settings.feed_on("watch") {
            return;
        }
        let watch = |settings: &crate::settings::Settings, kind: &str, line: String| {
            let mut card = Card::new(&format!("watch-{kind}"), line, heading(settings, "hero", "Keep an eye out"), lore::Part::Vergil).on(server, &server_name);
            if kind != "first-time-quiet" {
                card = card.about(&id, &name);
                card.problem = format!("watch:{kind}:{id}");
            }
            card
        };
        if self.settings.on("notes.enabled") {
            let watched = self.settings.list("notes.watch_flags");
            let flags: Vec<(String, Option<String>)> = vergil::Book::new(cx.db)
                .player(&id)
                .ok()
                .flatten()
                .map(|p| {
                    cx.db
                        .prepare("SELECT flag, why FROM flags WHERE player = ?1")
                        .and_then(|mut s| s.query_map([p.key], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            for (flag, why) in flags.into_iter().filter(|(f, _)| watched.contains(f)) {
                let line = say(&self.settings, "watch.flagged", &[("player", shown.as_str()), ("flag", &format!("**{}**", clean(&flag))), ("why", &why.filter(|w| !w.is_empty()).map(|w| format!(": {}", clean(&w))).unwrap_or_default())]);
                let mut card = watch(&self.settings, "flagged-joined", line);
                card.colour = self.settings.get(&format!("notes.flags.{flag}")).as_str().map(str::to_owned);
                self.deliver(cx, card);
            }
        }
        let back_minutes = self.settings.number("feed.watch.back_after_kick_minutes");
        if let Some((at, by, reason)) = self.kicked_lately(cx, &id, (back_minutes * 60.0) as i64) {
            let line = say(&self.settings, "watch.back", &[
                ("player", shown.as_str()),
                ("minutes", &minutes_words(cx.clock.wall - at)),
                ("by", &clean(&by)),
                ("reason", &if reason.is_empty() { String::new() } else { format!(": {}", clean(&vergil::action::plain_kick_reason(&reason))) }),
            ]);
            let card = watch(&self.settings, "back-after-kick", line);
            self.deliver(cx, card);
        }
        if let Some((staff_id, staff_name)) = self.lookalike(cx, &id, &name) {
            let line = say(&self.settings, "watch.lookalike", &[("player", shown.as_str()), ("staff", tagged(&staff_name, &staff_id, "", "", false).as_str())]);
            let card = watch(&self.settings, "staff-lookalike", line);
            self.deliver(cx, card);
        }
        let on = self.servers.get(&server).map_or(0, |s| s.players.len());
        if !gone && last_seen.is_none() && on as f64 <= self.settings.number("feed.watch.quiet_players") {
            let line = say(&self.settings, "watch.quiet", &[("player", shown.as_str()), ("players", &on.to_string())]);
            let card = watch(&self.settings, "first-time-quiet", line);
            self.deliver(cx, card);
        }
    }

    /// Their last kick, if the server's block ended under `seconds` ago, or hasn't yet: (when, by whom, why). An event
    /// rule's kick is never one, timed or not: it's logged, and nothing in moderation acts on it
    /// (`design/event-rules-next.md`).
    fn kicked_lately(&self, cx: &Cx<'_>, player: &str, seconds: i64) -> Option<(i64, String, String)> {
        let key = vergil::Book::new(cx.db).player(player).ok().flatten()?.key;
        let rows: Vec<(String, i64, String, String, Option<i64>)> = cx
            .db
            .prepare(
                "SELECT kind, time, by_name, reason, duration FROM actions WHERE player = ?1 AND kind IN ('kick', 'pardon', 'ban', 'unban') AND ok = 1 AND dry_run = 0
                 AND source <> 'rule' ORDER BY id DESC LIMIT 8",
            )
            .and_then(|mut s| s.query_map([key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect())
            .unwrap_or_default();
        let (kind, time, by, reason, duration) = rows.first()?.clone();
        let is_kick = |kind: &str, duration: Option<i64>| kind == "kick" || (kind == "ban" && duration.is_some());
        if !is_kick(&kind, duration) {
            return None; // let back, or banned for good
        }
        let mut kicks = 1;
        let mut later = time;
        for (kind, at, _, _, duration) in rows.iter().skip(1) {
            if is_kick(kind, *duration) {
                if later - at >= 86_400 {
                    break;
                }
                kicks += 1;
                later = *at;
            }
        }
        const BLOCKS: [i64; 4] = [600, 1800, 3600, 7200];
        let block = duration.unwrap_or(BLOCKS[(kicks - 1).min(3)]);
        (cx.clock.wall - time <= block + seconds).then_some((time, by, reason))
    }

    /// A member of staff whose name this is close to, when it isn't them: names can't be trusted, IDs can.
    fn lookalike(&self, cx: &Cx<'_>, player: &str, name: &str) -> Option<(String, String)> {
        let wanted = skeleton(name);
        if wanted.is_empty() {
            return None;
        }
        let staff: Vec<(String, String)> = cx
            .db
            .prepare("SELECT p.player_id, p.name FROM ranks r JOIN players p ON p.id = r.player WHERE r.rank IN ('moderator', 'admin', 'faculty', 'probationary') AND p.name != ''")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        staff.into_iter().find(|(id, staff_name)| id != player && alike(&wanted, &skeleton(staff_name)) >= LOOKALIKE)
    }

    // ---- where it goes ------------------------------------------------------------------------------------------

    /// The channel a card's kind goes to, if its feed is on and its line posts: (channel, public allowed).
    pub(crate) fn wanted(&self, card: &Card) -> Option<(String, bool)> {
        let feed = feed_of(&card.kind);
        let switched = match feed {
            "tickets" => true,
            "reports" => self.settings.on("reports.enabled"),
            "appeals" => self.settings.on("appeals.enabled"),
            "contact" => self.settings.on("contact.enabled"),
            "seeding" => self.settings.on("status.seeding.enabled"),
            "notify" => self.settings.on("notify.enabled"),
            other => self.settings.feed_on(other),
        };
        if !switched || self.settings.mode() != "bot" {
            return None;
        }
        let line = self.settings.kind(&card.kind);
        if !line.post {
            return None;
        }
        let options = self.settings.feed(feed);
        if let Some((_, name)) = &card.server
            && let Some(Value::Array(servers)) = options.get("servers")
            && !servers.iter().any(|s| s.as_str() == Some("*") || s.as_str() == Some(name.as_str()))
            && !matches!(card.reach, Reach::Every | Reach::Player)
        {
            return None; // another server's
        }
        if let Some(Value::Array(sources)) = options.get("sources")
            && !card.source.is_empty()
            && !sources.iter().any(|s| s.as_str() == Some("*") || s.as_str() == Some(card.source.as_str()))
        {
            return None;
        }
        let public = options.get("public").and_then(Value::as_bool).unwrap_or(false);
        let channel = if line.channel.is_empty() { feed.to_owned() } else { line.channel };
        Some((channel, public))
    }

    /// A card where it should be: a ticket, a line in a log (a card filed away when it's about a player), or a post.
    pub(crate) fn deliver(&mut self, cx: &Cx<'_>, card: Card) {
        let Some((mut channel, public)) = self.wanted(&card) else { return };
        let staff = !matches!(feed_of(&card.kind), "servers" | "games" | "seeding" | "notify");
        if staff && self.reads_by_everyone(&channel, public) {
            self.say_once(&format!("public:{channel}"), crate::bot::Level::Warning, format!(
                "Discord: {channel} can be read by everyone, so {} isn't posted there: make it private, or say it's meant (feeds.public)",
                card.kind
            ));
            return;
        }
        let line = self.settings.kind(&card.kind);
        let mut shape = line.shape.unwrap_or_else(|| crate::settings::shape_of(&channel));
        if card.decided && shape == Shape::Ticket {
            channel = "logs".to_owned(); // a person's doing is on the record, wherever its kind's tickets go
            shape = Shape::Log;
        }
        if shape == Shape::Ticket || (shape == Shape::Log && !card.subject.is_empty()) {
            self.open(cx, card, &channel, public);
            return;
        }
        if card.merge {
            let key = (card.kind.clone(), card.server.as_ref().map(|(id, _)| *id));
            let now = cx.clock.mono;
            if let Some(burst) = self.bursts.get_mut(&key)
                && now < burst.until
            {
                burst.waiting.push(card);
                return;
            }
            if let Some(burst) = self.bursts.remove(&key)
                && !burst.waiting.is_empty()
            {
                let merged = crate::card::merged(&burst.waiting);
                self.send_line(cx, &merged, &channel, shape);
            }
            let merge = self.settings.feed(feed_of(&card.kind)).get("merge_seconds").and_then(Value::as_f64).unwrap_or(30.0);
            self.bursts.insert(key, Burst { until: now + Duration::from_secs_f64(merge.max(0.0)), waiting: Vec::new() });
        }
        self.send_line(cx, &card, &channel, shape);
    }

    /// Bursts whose window is over: what waited goes as one.
    pub(crate) fn flush_bursts(&mut self, cx: &Cx<'_>) {
        let now = cx.clock.mono;
        let over: Vec<(String, Option<i64>)> = self.bursts.iter().filter(|(_, b)| now >= b.until).map(|(k, _)| k.clone()).collect();
        for key in over {
            let Some(burst) = self.bursts.remove(&key) else { continue };
            if burst.waiting.is_empty() {
                continue;
            }
            let merged = crate::card::merged(&burst.waiting);
            if let Some((channel, _)) = self.wanted(&merged) {
                let shape = self.settings.kind(&merged.kind).shape.unwrap_or_else(|| crate::settings::shape_of(&channel));
                self.send_line(cx, &merged, &channel, shape);
            }
        }
    }

    /// A post, or a log's line: a card in a post channel (unless `style` is compact), one line in a log.
    fn send_line(&mut self, cx: &Cx<'_>, card: &Card, channel: &str, shape: Shape) {
        let id = self.channel_id(channel);
        if id.is_empty() {
            return;
        }
        let line = self.settings.kind(&card.kind);
        let colour = self.settings.colour(&card.colour.clone().or(line.colour.clone()).unwrap_or_default());
        let mention = self.mentions(&line.ping);
        // `style` is [feeds]' for them all, or a feed's own (it read [feeds]' alone, so a feed's own did nothing)
        let style = self.settings.feed(feed_of(&card.kind)).get("style").and_then(Value::as_str).unwrap_or("card").to_owned();
        let compact = shape == Shape::Log || style == "compact";
        let mut body = if compact {
            let text = format!("{}{}", mention, card.compact());
            json!({"content": crate::clean::cut(&text, 1990)})
        } else {
            let mut body = json!({"embeds": [crate::card::embed(&self.settings, card, colour)]});
            if !mention.is_empty() {
                body["content"] = json!(mention.trim_end());
            }
            body
        };
        body["allowed_mentions"] = self.allowed(&line.ping);
        // A line (a log's, or a compact post) shows no previews of the links in it, a player's among them (decided
        // 22 December 2026); a card's embed is the bot's own, which the flag would hide
        let flags = if line.silent && mention.is_empty() { crate::model::SILENT } else { 0 } | if compact { crate::model::NO_PREVIEWS } else { 0 };
        if flags != 0 {
            body["flags"] = json!(flags);
        }
        // A post's files (D21): what fits goes, what doesn't is named in it
        let files = if card.files.is_empty() { Vec::new() } else { self.attach(&mut body, card.files.clone()) };
        // A game's kill feed going up with its post: Discord holds it from then (D22)
        let kills = card
            .keep_as
            .strip_prefix("game:")
            .and_then(|game| game.parse::<i64>().ok())
            .filter(|game| files.iter().any(|file| file.name == crate::standings::kill_feed_file(*game)));
        let call = Call::new(Method::Post, format!("channels/{id}/messages"), Some(body)).with_files(files);
        let priority = if card.urgent { Priority::Alert } else if shape == Shape::Log { Priority::Moderation } else { Priority::Status };
        let then = if let Some(game) = kills {
            Then::GameKept { key: card.keep_as.clone(), channel: id.clone(), game }
        } else if !card.keep_as.is_empty() {
            Then::Kept { key: card.keep_as.clone(), channel: id.clone(), pin: false }
        } else if matches!(card.kind.as_str(), "servers-restart-planned" | "servers-countdown" | "seeding-wanted") && card.server.is_some() {
            Then::Kept { key: format!("news:{}:{}", card.kind, card.server.as_ref().map_or(0, |(s, _)| *s)), channel: id.clone(), pin: false }
        } else {
            Then::Line { channel: id.clone(), remove_after: line.remove_after }
        };
        let mut job = Queued::new(call, priority, format!("channel:{id}"), card.kind.clone(), then).tagged(format!("channel:{id}"));
        if card.kind == "servers-countdown" {
            job = job.until(cx.clock.mono + Duration::from_secs(900));
        }
        self.put(cx, job);
    }

    // ---- calls for an admin ---------------------------------------------------------------------------------------

    /// `!calladmin`, or a word that calls: staff told, unless this player called a moment ago (kept in `cooldowns`, so
    /// a restart doesn't let the next call straight through). False when it reaches nobody.
    pub(crate) fn call(&mut self, cx: &Cx<'_>, server: i64, player: &str, name: &str, why: &str) -> bool {
        let key = format!("call:{player}");
        if store::cooldown(cx.db, &key, cx.clock.wall).ok().flatten().is_some() {
            return false;
        }
        let options = self.settings.feed("calls");
        let server_name = self.server_name(cx, server);
        let line = say(&self.settings, "calls.called", &[
            ("player", tagged(name, player, &server_name, "", true).as_str()),
            ("why", &if why.is_empty() { String::new() } else { format!(": {}", clean(why)) }),
        ]);
        let mut card = Card::new("calls-called", line, heading(&self.settings, "hero", "A call for an admin"), lore::Part::Vergil).on(server, &server_name);
        let recent = self.recent_chat(cx, server, options.get("recent_lines").and_then(Value::as_u64).unwrap_or(5) as usize);
        if !recent.is_empty() {
            card.fields.push((say(&self.settings, "calls.recent", &[]), crate::clean::cut(&recent.join("\n"), crate::card::MOST_FIELD)));
        }
        card.urgent = true;
        card.owner = Owner::People;
        let Some((channel, public)) = self.wanted(&card) else { return false };
        // A channel Discord refused, or one anyone can read (a call's never posted there), reaches nobody: they're
        // told so, never that the staff have it
        let id = self.channel_id(&channel);
        if id.is_empty() || self.blocked.contains_key(&format!("channel:{id}")) || self.reads_by_everyone(&channel, public) {
            return false;
        }
        let cooldown = options.get("cooldown_seconds").and_then(Value::as_f64).unwrap_or(300.0) as i64;
        let _ = store::set_cooldown(cx.db, &key, Some(cx.clock.wall + cooldown.max(1)));
        self.deliver(cx, card);
        let text = lore::callout("request", &format!("{name} called for an admin{}", if why.is_empty() { ".".to_owned() } else { format!(": {why}") }));
        self.tell_staff(cx, &text.unwrap_or_default(), player);
        true
    }

    /// Every moderator and up on any server, privately: for what they're the only staff who can hear.
    pub(crate) fn tell_staff(&mut self, cx: &Cx<'_>, text: &str, skip: &str) {
        if !self.settings.get("reports.tell_in_game").as_bool().unwrap_or(true) || text.is_empty() {
            return;
        }
        let book = vergil::Book::new(cx.db);
        let mut told = Vec::new();
        for server in self.servers.values().filter(|s| s.connected) {
            for player in &server.players {
                if player.id != skip && book.rank_by_id(&player.id).is_ok_and(|r| r >= vergil::Rank::Moderator) {
                    told.push((server.id, player.id.clone()));
                }
            }
        }
        for (server, player) in told {
            self.out.push(crate::bot::Effect::Tell { server, player, text: text.to_owned() });
        }
    }
}

/// "just then", or "5 minutes before".
pub(crate) fn how_long_before(seconds: i64) -> String {
    if seconds < 60 { "just then".to_owned() } else { format!("{} before", vergil::time::describe_time(seconds as u64)) }
}

/// "under a minute", or the time in words, to the minute.
pub(crate) fn minutes_words(seconds: i64) -> String {
    if seconds < 60 { "under a minute".to_owned() } else { vergil::time::describe_time((seconds as u64 / 60) * 60) }
}

impl Card {
    /// The log a finished card of this owner goes to.
    pub(crate) fn owner_log(&self) -> String {
        if self.owner == Owner::People { "logs".to_owned() } else { "huragok-logs".to_owned() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staff_lookalike_is_told_apart_by_how_a_name_looks_at_a_glance() {
        assert!(alike(&skeleton("M0d Alice"), &skeleton("Mod Alice")) >= LOOKALIKE);
        assert!(alike(&skeleton("Bravo"), &skeleton("Mod Alice")) < LOOKALIKE);
        assert_eq!(skeleton("A l1ce_"), "allce");
    }
}
