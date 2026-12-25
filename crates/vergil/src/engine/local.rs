//! Moderation without the game: what the local connection asks (`huragok players`, `ban`, `kick`, `mute`…), and what
//! the GUI and Discord ask the same way. Each runs the same command a moderator types in game: from the local
//! connection as the host (the host rank, D24: the machine is theirs), named "Host" unless the request says who; from
//! Discord as
//! the member who pressed or typed, at the rank their roles give them ([`Vergil::discord`]). The same guards, the same
//! ledger (with the member's ID in `by_member`), the same words back.
//!
//! The other way round, the bot's own commands players type in game (`!calladmin`, `!report`, `!link`, `!mods`,
//! `!reports`) are Vergil's to recognise and the bot's to answer: [`Vergil::set_bot_commands`] says which there are
//! now, and each typed is handed on as an [`super::Effect::Bot`].

use super::commands::Caller;
use super::{Cx, Effect, Level, Vergil};
use crate::command::{RESERVED, find_spec};
use crate::rank::{Needs, Rank};
use crate::rules::WordRule;
use crate::tag::tag;

/// What's asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Who's on: every server, or one by name.
    Players {
        /// The server's name; `None` for every server.
        server: Option<String>,
    },
    /// `ban`, `unban`, `kick`, `mute`, `unmute`, `pardon` (let back from a kick) or `warn`.
    Act {
        /// The verb.
        verb: String,
        /// The player: a name (spaces and all), a player ID or its first 8 characters, `@n`.
        player: String,
        /// For how long: `30m`, `7d`, `perm`.
        time: Option<String>,
        /// Why.
        reason: String,
        /// A mute's kind, and whether they're told (P15); a plain one for the rest.
        how: crate::mute::MuteHow,
    },
    /// A player's strikes.
    Strikes {
        /// The player.
        player: String,
    },
    /// A player's strikes cleared (`!pardonplayer`): on one list, or every one.
    ClearStrikes {
        /// The player.
        player: String,
        /// A list's name; `None` for every one.
        rule: Option<String>,
        /// Why.
        reason: String,
    },
    /// A word rule written whole (the window, `huragok rules add|edit`): a new one (`id` none) or one changed.
    RuleSave {
        /// The rule's id; none for a new one.
        id: Option<i64>,
        /// Its name (kept in lower case, as `!banword` keeps it).
        name: String,
        /// Its words, one each (`word`, `word*`, `*word*`, `-exception`).
        words: Vec<String>,
        /// Its steps as `rules::steps_text` writes them; `report` (or nothing) for a rule that only reports.
        steps: String,
        /// Player names are checked against it too.
        match_names: bool,
    },
    /// A word rule taken off: retired when strikes point at it (they keep their history), never deleted then.
    RuleRetire {
        /// Its name or id.
        rule: String,
    },
    /// A word rule moved one place up or down the list.
    RuleMove {
        /// Its name or id.
        rule: String,
        /// Up (else down).
        up: bool,
    },
    /// A name banned (`!banname`): whoever uses it is kicked as they join, and whoever's on with it now.
    NameBan {
        /// The name.
        name: String,
        /// A note kept beside it.
        note: String,
    },
    /// A banned name lifted (`!unbanname`).
    NameLift {
        /// The name.
        name: String,
        /// Its id in the banned names, when known (the window's, whose lists are cleaned for the screen): the name as
        /// kept is lifted, whatever characters it holds.
        id: Option<i64>,
    },
    /// A player moved to a team (`!team`, D32), wherever they're on.
    Team {
        /// The player: a name, a player ID or its start, `@n`.
        player: String,
        /// The team: red, blue, green, orange, purple, gold, brown or pink.
        team: String,
    },
    /// Someone let through the VPN block (`!vpnallow`), or their allowance taken back (`!vpnrevoke`): P12.
    Vpn {
        /// Let through (else revoked).
        allow: bool,
        /// A player (a name, a player ID or its start, `@n`), an address or a range.
        target: String,
        /// Why, kept beside it.
        note: String,
    },
    /// Findings marked seen (`!clearfindings`, C7; D35): one by its number, everything about or by a player, or `all`.
    ClearFindings {
        /// A finding's number, a player (a name, a player ID or its start), or `all`.
        what: String,
    },
    /// A server's teams shuffled (`!shuffle`, D32).
    Shuffle {
        /// The server.
        server: i64,
    },
    /// A server's team balance run once (`!balance`, C2).
    Balance {
        /// The server.
        server: i64,
    },
    /// Who may use a command (D45, D47): a rank, `off`, or `default` (its own again).
    CommandRank {
        /// The command, with its prefix or without.
        command: String,
        /// everyone, member, probationary, moderator, admin, faculty, host, off or default.
        rank: String,
    },
    /// A player's rank set by the host, who may give any (faculty are the host's to make). The local connection is
    /// the only way to the host rank (D24): given or taken here alone.
    Rank {
        /// The player: a name, a player ID or its start.
        player: String,
        /// The rank: player (none), member, probationary, moderator, admin, faculty, host.
        rank: String,
        /// The host said yes to the extra confirm giving faculty or the host asks (the window's, the terminal's or
        /// `--yes`): without it, neither is given.
        sure: bool,
    },
}

/// Someone acting from Discord: what Vergil knows them by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Their Discord ID (the ledger's `by_member`).
    pub member: String,
    /// As players read who acted ("Alice", or `shown_as`'s words for them).
    pub name: String,
    /// The rank their roles give them, as it runs in game.
    pub rank: Rank,
    /// The player their account is linked to, if any.
    pub player: Option<String>,
    /// The server a command that needs one runs on (`!say`, the voice toggles); `None` for the rest.
    pub server: Option<i64>,
}

/// What a ban's message adds while the bot takes appeals (`appeals.in_reason`), for whoever reads it trying to get
/// back in: `{code}` is the player's appeal code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppealNote {
    /// The words, `{code}` among them or not.
    pub text: String,
    /// What can be appealed (`ban`, `kick`, `mute`): the note goes on a ban for good when `ban` is here, on a timed
    /// kick when `kick` is.
    pub kinds: Vec<String>,
}

/// A command of the Discord bot's, as players type it in game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCommand {
    /// What's typed after the prefix.
    pub name: &'static str,
    /// What follows it.
    pub usage: &'static str,
    /// What it does, in a few words.
    pub help: &'static str,
    /// Who may use it, unless `command_ranks` says otherwise.
    pub rank: Rank,
}

/// One of the bot's commands, typed in game: who typed what, where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotAsk {
    /// The server it was typed on.
    pub server: i64,
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Their #number there.
    pub number: u32,
    /// Their rank.
    pub rank: Rank,
    /// The command.
    pub word: String,
    /// What followed it.
    pub rest: String,
}

/// Someone on a server, for a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The server.
    pub server: String,
    /// Their #number there.
    pub number: u32,
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Written the one way: `Name 1a2b3c4d (#4) [Server]`.
    pub tag: String,
    /// Their rank.
    pub rank: String,
    /// Muted, as the server says.
    pub muted: bool,
    /// Their team, as the server says (`Red`; empty in a free-for-all).
    pub team: String,
    /// Their service tag (empty: none).
    pub service_tag: String,
}

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Reply {
    /// It was done (or there was nothing wrong with asking).
    pub ok: bool,
    /// What happened, in the host's words.
    pub message: String,
    /// Who's on, for `players`.
    pub listed: Vec<Listed>,
}

/// A name as one line's player: in quotes when it holds spaces, so the longest-name rule can't take a time or a
/// reason for part of it.
fn quoted(player: &str) -> String {
    let player = player.trim();
    if player.contains(' ') && !player.contains('"') { format!("\"{player}\"") } else { player.to_owned() }
}

impl Vergil {
    /// One request from outside a game, by `by` (empty: "Host").
    pub fn request(&mut self, cx: &Cx<'_>, ask: Ask, by: &str) -> Reply {
        self.stamp(cx);
        let name = if by.trim().is_empty() { "Host".to_owned() } else { by.trim().to_owned() };
        let mut caller = Caller { server: None, id: String::new(), name, number: 0, rank: Rank::Host, key: None, source: "huragok", member: None, kind: crate::mute::MuteKind::All, out: Vec::new() };
        let before = self.acts;
        let mut acting = false;
        match ask {
            Ask::Players { server } => {
                let listed = self.listed(cx, server.as_deref());
                let message = if listed.is_empty() {
                    "Nobody is on.".to_owned()
                } else {
                    listed.iter().map(|l| format!("{}  {}{}", l.tag, l.rank, if l.muted { "  muted" } else { "" })).collect::<Vec<_>>().join("\n")
                };
                return Reply { ok: true, message, listed };
            }
            Ask::Act { verb, player, time, reason, how } => {
                let known = ["ban", "unban", "kick", "mute", "shadowmute", "unmute", "pardon", "warn"];
                if !known.contains(&verb.as_str()) {
                    return Reply { ok: false, message: format!("'{verb}' isn't one of {}", known.join(", ")), listed: Vec::new() };
                }
                acting = true;
                // A mute's kind is the form's (the window's picks, `huragok mute --kind`), and a shadow one is
                // `!shadowmute`: never words in what's typed
                let verb = if verb == "mute" && how.shadow { "shadowmute".to_owned() } else { verb };
                if verb == "mute" || verb == "shadowmute" {
                    caller.kind = how.kind;
                }
                // The form keeps the time and the reason apart, and so do the words they make (the audit of 7
                // December 2026, A1): a time that doesn't read as one is refused, never taken for the reason's start
                // ("1 hour" muted for good), and the reason goes in quotes, so one starting "7d" or "perm" is only a
                // reason (it made a ban a 7-day kick)
                let time = time.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
                if let Some(time) = &time
                    && !crate::time::reads_as_time(time)
                {
                    let why = crate::time::TimeError::NotATime(time.clone());
                    return Reply { ok: false, message: format!("Nothing was done: {why} (perm: for good)."), listed: Vec::new() };
                }
                let reason = reason.trim();
                let reason = if reason.is_empty() { String::new() } else { format!("\"{reason}\"") };
                let text = [quoted(&player), time.unwrap_or_default(), reason].iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(" ");
                self.run(cx, &mut caller, &verb, &text);
            }
            Ask::Strikes { player } => self.run(cx, &mut caller, "strikes", &quoted(&player)),
            Ask::RuleSave { id, name, words, steps, match_names } => {
                let ok = self.rule_save(cx, &mut caller, id, &name, &words, &steps, match_names);
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::RuleRetire { rule } => {
                let ok = self.rule_retire(cx, &mut caller, &rule);
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::RuleMove { rule, up } => {
                let ok = self.rule_move(cx, &mut caller, &rule, up);
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::NameBan { name, note } => {
                let before = self.banned.len();
                self.ban_a_name(cx, &mut caller, &name, note.trim(), None);
                let ok = self.banned.len() > before;
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::NameLift { name, id } => {
                // By its id: the name as kept, a right-to-left override or a zero-width space in it, which the window
                // shows cleaned (as ?) and couldn't send back as it is (the audit of 7 December 2026, G8)
                let name = match id {
                    None => name,
                    Some(id) => match self.db("the banned names", cx.book.banned_names()).into_iter().find(|(row, ..)| *row == id) {
                        Some((_, kept, _, _)) => kept,
                        None => return Reply { ok: false, message: format!("{} isn't a banned name any more.", name.trim()), listed: Vec::new() },
                    },
                };
                let before = self.banned.len();
                self.run(cx, &mut caller, "unbanname", name.trim());
                let ok = self.banned.len() < before;
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::Team { player, team } => {
                acting = true;
                self.run(cx, &mut caller, "team", &format!("{} {team}", quoted(&player)));
            }
            Ask::Vpn { allow, target, note } => {
                acting = true;
                let words = [quoted(&target), if allow && !note.trim().is_empty() { format!("\"{}\"", note.trim()) } else { String::new() }];
                let text = words.iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(" ");
                self.run(cx, &mut caller, if allow { "vpnallow" } else { "vpnrevoke" }, &text);
            }
            Ask::Shuffle { server } => {
                acting = true;
                caller.server = Some(server);
                self.run(cx, &mut caller, "shuffle", "");
            }
            Ask::Balance { server } => {
                caller.server = Some(server);
                self.run(cx, &mut caller, "balance", "");
                let ok = caller.out.last().is_some_and(|line| line.starts_with("Balancing"));
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::ClearFindings { what } => {
                self.run(cx, &mut caller, "clearfindings", &quoted(&what));
                let ok = caller.out.last().is_some_and(|line| line.starts_with("Cleared"));
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::CommandRank { command, rank } => {
                let ok = self.command_rank_set(cx, &mut caller, &command, &rank);
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::Rank { player, rank, sure } => {
                let ok = self.rank_set(cx, &mut caller, &player, &rank, sure);
                return Reply { ok, message: caller.out.join("\n"), listed: Vec::new() };
            }
            Ask::ClearStrikes { player, rule, reason } => {
                acting = true;
                let text = [quoted(&player), rule.unwrap_or_else(|| "all".to_owned()), reason].iter().filter(|w| !w.is_empty()).cloned().collect::<Vec<_>>().join(" ");
                let strikes_before = self.acts;
                self.run(cx, &mut caller, "pardonplayer", &text);
                // Clearing strikes is done when the reply says so, whether or not a ban came off with them
                if self.acts == strikes_before && caller.out.iter().any(|l| l.contains("cleared")) {
                    self.acts += 1;
                }
            }
        }
        let ok = !acting || self.acts > before;
        Reply { ok, message: caller.out.join("\n"), listed: Vec::new() }
    }

    /// One in-game command from Discord, run as `member` at their rank: the same guards as in game (the command's
    /// rank, switched off, nobody of their rank or above), the same ledger with their Discord ID beside their name;
    /// a probationary moderator's acting command becomes a request. `ok` says whether it acted (or, for one that only
    /// looks, ran at all); the message is what the game would have told them.
    pub fn discord(&mut self, cx: &Cx<'_>, member: &Member, word: &str, rest: &str) -> Reply {
        self.discord_mute(cx, member, word, rest, crate::mute::MuteKind::All)
    }

    /// The same, with what a Discord form picked for a mute (`/mute`'s and a ticket card's **silence**: voice or text
    /// only); a shadow mute is `shadowmute`, its own command and rank.
    pub fn discord_mute(&mut self, cx: &Cx<'_>, member: &Member, word: &str, rest: &str, kind: crate::mute::MuteKind) -> Reply {
        self.stamp(cx);
        let word = word.trim().trim_start_matches(self.settings.prefix.as_str()).to_lowercase();
        let (word, rest) = crate::command::same_as(&word, rest);
        let (word, rest) = (word.to_owned(), rest.to_owned());
        let rest = rest.as_str();
        let key = member.player.as_ref().and_then(|id| self.db("a player", cx.book.player(id)).map(|p| p.key));
        let mut caller = Caller {
            server: member.server,
            id: String::new(),
            name: member.name.clone(),
            number: 0,
            rank: member.rank,
            key,
            source: "discord",
            member: Some(member.member.clone()),
            kind,
            out: Vec::new(),
        };
        let p = self.settings.prefix.clone();
        if RESERVED.contains(&word.as_str()) {
            return Reply { ok: false, message: format!("{p}{word} is a vote in game, not a command."), listed: Vec::new() };
        }
        let Some(spec) = find_spec(&word) else {
            return Reply { ok: false, message: format!("There's no {p}{word}."), listed: Vec::new() };
        };
        let request = match self.member_may(cx, member, spec) {
            Ok(request) => request,
            Err(message) => return Reply { ok: false, message, listed: Vec::new() },
        };
        let text = format!("{} ({}) from Discord {} {p}{word} {rest}", member.name, member.rank.word(), if request { "asked for" } else { "ran" });
        self.log(Level::Debug, member.server, "command", text);
        let before = self.acts;
        let requests_before = self.db("the requests", cx.book.waiting_requests()).len();
        if request {
            self.request_of(cx, &mut caller, spec.name, rest);
        } else {
            self.run(cx, &mut caller, spec.name, rest);
        }
        let ok = if request {
            self.db("the requests", cx.book.waiting_requests()).len() > requests_before
        } else {
            !spec.acts || self.acts > before
        };
        Reply { ok, message: caller.out.join("\n"), listed: Vec::new() }
    }

    /// Whether a Discord member may run a command: `Ok(true)` as a request (a probationary moderator's acting
    /// command), `Ok(false)` as themselves; why not, in Vergil's words.
    fn member_may(&mut self, cx: &Cx<'_>, member: &Member, spec: &crate::command::Spec) -> Result<bool, String> {
        self.may_run(cx, member.rank, spec, false)
    }

    /// Whether a Discord member may run a command that the service carries out itself (`!checkip`, P13: its answer
    /// comes from every server, later): the same rank check as [`Vergil::discord`], logged; why not, in Vergil's words.
    pub fn may_use(&mut self, cx: &Cx<'_>, member: &Member, word: &str) -> Result<(), String> {
        self.stamp(cx);
        let word = word.trim().trim_start_matches(self.settings.prefix.as_str()).to_lowercase();
        let Some(spec) = find_spec(&word) else { return Err(format!("There's no {}{word}.", self.settings.prefix)) };
        match self.member_may(cx, member, spec)? {
            true => Err(format!("{}{word} is for moderators; a request can't be made of it.", self.settings.prefix)),
            false => {
                self.log(Level::Debug, member.server, "command", format!("{} ({}) from Discord ran {}{word}", member.name, member.rank.word(), self.settings.prefix));
                Ok(())
            }
        }
    }

    /// The bot's own commands players can type in game now (`!calladmin`, `!report`…): none while it's off, so
    /// `!help` never offers what would reach nobody.
    pub fn set_bot_commands(&mut self, commands: Vec<BotCommand>) {
        self.bot_commands = commands;
    }

    /// What a ban's message adds while the bot takes appeals: `None` while it doesn't (no Discord to appeal on).
    pub fn set_appeal_note(&mut self, note: Option<AppealNote>) {
        self.appeal_note = note.filter(|n| !n.text.trim().is_empty());
    }

    /// One of the bot's commands typed in game: the rank it needs, then handed on.
    pub(super) fn bot_command(&mut self, cx: &Cx<'_>, c: &mut Caller, bot: &BotCommand, rest: &str) {
        let p = self.settings.prefix.clone();
        match self.needs(cx, bot.name, bot.rank) {
            Needs::Off => {
                c.reply(format!("{p}{} is switched off here.", bot.name));
                return;
            }
            Needs::Rank(needed) if c.rank < needed => {
                c.reply(format!("{p}{} is for {} and up.", bot.name, needed.plural()));
                return;
            }
            Needs::Rank(_) => {}
        }
        let used = (c.id.clone(), bot.name.to_owned());
        if c.rank < Rank::Admin && self.used.get(&used).is_some_and(|at| cx.clock.mono.duration_since(*at) < self.settings.command_cooldown) {
            return;
        }
        self.used.insert(used, cx.clock.mono);
        let Some(server) = c.server else { return };
        self.out.push(Effect::Bot(BotAsk {
            server,
            id: c.id.clone(),
            name: c.name.clone(),
            number: c.number,
            rank: c.rank,
            word: bot.name.to_owned(),
            rest: rest.trim().to_owned(),
        }));
    }

    /// Everyone on, on every server (or one), written the one way.
    fn listed(&mut self, cx: &Cx<'_>, server: Option<&str>) -> Vec<Listed> {
        let wanted = server.map(str::to_lowercase).filter(|s| !s.is_empty() && s != "all");
        let mut out = Vec::new();
        let views: Vec<(String, Vec<super::Player>)> = self
            .servers
            .values()
            .filter(|s| s.connected && wanted.as_ref().is_none_or(|w| s.name.to_lowercase() == *w))
            .map(|s| (s.name.clone(), s.players.values().cloned().collect()))
            .collect();
        for (name, players) in views {
            for p in players {
                let rank = self.rank(cx, &p.id);
                out.push(Listed {
                    server: name.clone(),
                    number: p.number,
                    tag: tag(&p.name, &p.id, &format!("#{}", p.number), &name, false),
                    id: p.id,
                    name: p.name,
                    rank: rank.said().to_owned(),
                    muted: p.muted,
                    team: p.team.clone().unwrap_or_default(),
                    service_tag: p.service_tag.clone().unwrap_or_default(),
                });
            }
        }
        out
    }
}

/// Why giving `rank` asks first, in the words the window and the terminal ask with (D24).
pub fn confirm_why(rank: Rank) -> &'static str {
    match rank {
        Rank::Host => "the host is the most powerful rank: every command, on everyone, faculty included, and Project Reclaimer's own Host role on every server",
        _ => "faculty is the most powerful rank anyone but the host can give: every command on everyone but the host, admins made and unmade, and the bot set up",
    }
}

impl Vergil {
    /// The live rule a name or id means.
    fn rule_named(&self, rule: &str) -> Option<WordRule> {
        let rule = rule.trim();
        rule.parse::<i64>().ok().and_then(|id| self.rules.get(id)).or_else(|| self.rules.called(rule)).cloned()
    }

    /// A word rule written whole, checked as every rule is (`RuleSet::edit`): refused with why, as a sentence.
    #[allow(clippy::too_many_arguments)] // a rule's parts
    fn rule_save(&mut self, cx: &Cx<'_>, c: &mut Caller, id: Option<i64>, name: &str, words: &[String], steps: &str, match_names: bool) -> bool {
        let name = name.trim().to_lowercase();
        let words: Vec<String> = words.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
        let steps = match crate::rules::steps_from_text(steps) {
            Ok(steps) => steps,
            Err(why) => {
                c.reply(format!("Not saved: {why}."));
                return false;
            }
        };
        let (id, position, before) = match id {
            Some(id) => match self.rules.get(id).cloned() {
                Some(rule) => (id, rule.position, Some(rule)),
                None => {
                    c.reply(format!("There's no word rule {id} in force: it may have been retired."));
                    return false;
                }
            },
            None => {
                let (id, position) = self.db("a word rule", cx.book.next_rule());
                (id, position, None)
            }
        };
        if words.is_empty() {
            c.reply("Not saved: a rule needs a word to catch at least.");
            return false;
        }
        let mut rule = WordRule::new(id, &name).with_words(words.iter());
        rule.position = position;
        rule.match_names = match_names;
        rule = match steps {
            None => rule.reporting(),
            Some(steps) => rule.with_steps(steps),
        };
        let ladder = if rule.report_only { "it only reports: a ticket for the staff, nothing in game".to_owned() } else { rule.ladder().join("; ") };
        if !self.save_rules(cx, c, vec![rule], &[]) {
            // Said as a sentence: "Not changed: …" from the rule set
            if let Some(last) = c.out.last_mut() {
                *last = format!("{}.", last.replacen("Not changed:", "Not saved:", 1).trim_end_matches('.'));
            }
            return false;
        }
        let what = match &before {
            None => format!("made the word rule {name}"),
            Some(before) if before.name != name => format!("changed the word rule {} (now {name})", before.name),
            Some(_) => format!("changed the word rule {name}"),
        };
        let count = format!("{} word{}", words.len(), if words.len() == 1 { "" } else { "s" });
        self.log(Level::Info, None, "rule", format!("{} {what}: {count}; {ladder}", c.name));
        c.reply(format!("The {name} rule is saved, with {count}: {ladder}."));
        true
    }

    /// A word rule taken off: retired when strikes point at it, else gone.
    fn rule_retire(&mut self, cx: &Cx<'_>, c: &mut Caller, rule: &str) -> bool {
        let Some(found) = self.rule_named(rule) else {
            c.reply(format!("There's no word rule {} in force.", rule.trim()));
            return false;
        };
        let struck = self.db("the strikes", cx.book.strikes_on_rule(found.id));
        if !self.save_rules(cx, c, Vec::new(), &[found.id]) {
            return false;
        }
        let how = if struck > 0 {
            format!("retired: its {struck} {} on the record", if struck == 1 { "strike stays" } else { "strikes stay" })
        } else {
            "taken off (it had no strikes)".to_owned()
        };
        self.log(Level::Info, None, "rule", format!("{} took the word rule {} off: {how}", c.name, found.name));
        c.reply(format!("The {} rule is {how}. It catches nothing from now on.", found.name));
        true
    }

    /// A word rule moved one place up or down.
    fn rule_move(&mut self, cx: &Cx<'_>, c: &mut Caller, rule: &str, up: bool) -> bool {
        let Some(found) = self.rule_named(rule) else {
            c.reply(format!("There's no word rule {} in force.", rule.trim()));
            return false;
        };
        let rules = self.rules.rules().to_vec();
        let at = rules.iter().position(|r| r.id == found.id).unwrap_or(0);
        let other = if up { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < rules.len()) };
        let Some(other) = other.map(|n| &rules[n]) else {
            c.reply(format!("The {} rule is {} already.", found.name, if up { "first" } else { "last" }));
            return false;
        };
        // Places may be equal (rules written by hand): the two get distinct ones, in the order wanted
        let (mine, theirs) = if found.position == other.position {
            if up { (other.position, other.position + 1) } else { (other.position + 1, other.position) }
        } else {
            (other.position, found.position)
        };
        self.db("a word rule", cx.book.swap_rules((found.id, mine), (other.id, theirs)));
        self.reload(cx);
        let place = if up { "above" } else { "below" };
        self.log(Level::Info, None, "rule", format!("{} moved the word rule {} {place} {}", c.name, found.name, other.name));
        c.reply(format!("The {} rule is now {place} {}.", found.name, other.name));
        true
    }

    /// A player's rank, set by the host (any rank: faculty and the host are the host's to make), every server's lists
    /// kept in step. Giving faculty or the host takes the host's extra confirm (`sure`, D24).
    fn rank_set(&mut self, cx: &Cx<'_>, c: &mut Caller, player: &str, rank: &str, sure: bool) -> bool {
        let Some(new) = Rank::parse(rank) else {
            c.reply(format!("'{}' isn't a rank: player (none), member, probationary, moderator, admin, faculty or host.", rank.trim()));
            return false;
        };
        let Some((target, _, _)) = self.target(cx, c, &quoted(player), crate::find::Scope::Seen, false, &|_| false) else { return false };
        let who = tag(&target.name, &target.id, "", "", false);
        let old = self.rank(cx, &target.id);
        if old == new {
            c.reply(format!("{who} is {} already.", if new == Rank::Player { "without a rank".to_owned() } else { new.a() }));
            return false;
        }
        if new.asks_first() && !sure {
            c.reply(format!("Not changed: giving {} asks for a confirm first ({}). Say yes in the window, or add --yes.", new.said(), confirm_why(new)));
            return false;
        }
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
        self.set_rank(cx, key, &target.id, old, new, &c.name, None);
        self.log(Level::Info, None, "rank", format!("{} set {}'s rank: {} -> {}", c.name, tag(&target.name, &target.id, "", "", true), old.word(), new.word()));
        if new > old {
            let line = format!("{} made you {} here.", c.name, new.a());
            for (server, _) in self.on(&target.id) {
                self.tell(server, &target.id, &lore::callout("promoted", &line).unwrap_or(line.clone()));
            }
        }
        let was = if old == Rank::Player { "had none".to_owned() } else { format!("was {}", old.a()) };
        c.reply(if new == Rank::Player { format!("{who} has no rank now ({was}).") } else { format!("{who} is {} now ({was}).", new.a()) });
        true
    }
}
