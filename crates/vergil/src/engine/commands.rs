//! The in-game commands (and the same commands from outside a game: the local connection, later the GUI and
//! Discord): who may run each, who it means, and what it does. Every command that names a player finds them through
//! [`crate::find`], with the same guards; nobody acts on someone of their own rank or above (faculty excepted); lifting
//! something takes the rank of whoever gave it.

use std::time::Duration;

use super::acting::{Act, Actor, Starts};
use super::watching::Striking;
use super::{Cx, Level, Line, Mode, Then, Vergil};
use crate::action::{Kind, ago, describe_left, plain_kick_reason, shown_kind};
use crate::command::{COMMANDS, NOT_IN_GAME, RESERVED, find_spec, looking};
use crate::find::{Candidate, Found, Roster, Scope, Split, find, split};
use crate::mute::{MuteHow, MuteKind};
use crate::ladder::{Next, live_strikes};
use crate::rank::{Needs, Rank};
use crate::rules::WordRule;
use crate::tag::{CHAT_LINE, is_player_id, tag};
use crate::text::{plain, plain_name};
use crate::time::{FOR_GOOD, Given, describe_time, is_time, time_first};

/// How long `!togglevoice` turns voice off: always (as decided, no other time).
const VOICE_OFF: u64 = 600;
/// A player's own `!respawn` once a minute at most (admins wait for nothing).
const RESPAWN_EVERY: Duration = Duration::from_secs(60);
/// Requests one probationary moderator may have waiting.
const MOST_REQUESTS: usize = 5;
/// Entries one list shows.
const LISTED: usize = 10;
/// Why a game command never makes or unmakes faculty or the host (D24).
pub(super) const MADE_ONLY_BY_THE_HOST: &str = "faculty and the host are given and taken only in Huragok's window or terminal, on the host's own machine.";

/// Who typed a command, and where its reply goes.
pub(super) struct Caller {
    /// The server it was typed on; `None` from outside a game.
    pub server: Option<i64>,
    /// Their player ID (empty for the host).
    pub id: String,
    /// Their name.
    pub name: String,
    /// Their #number there.
    pub number: u32,
    /// Their rank.
    pub rank: Rank,
    /// Their `players.id`.
    pub key: Option<i64>,
    /// How it came: `command` (in game), `huragok` (the local connection), `discord`.
    pub source: &'static str,
    /// The Discord member's ID, when it came from Discord.
    pub member: Option<String>,
    /// What a mute silences, when a form picked it (Discord's `/mute` and a ticket card's Mute, the window, the
    /// terminal): never typed in game, where `!mute` and `!shadowmute` silence both (decided 3 December 2026).
    pub kind: MuteKind,
    /// What's said back.
    pub out: Vec<String>,
}

impl Caller {
    pub fn reply(&mut self, text: impl Into<String>) {
        self.out.push(text.into());
    }

    pub fn actor(&self) -> Actor {
        Actor { name: self.name.clone(), key: self.key, rank: self.rank, member: self.member.clone() }
    }

    fn picks_key(&self) -> String {
        match (&self.member, self.id.is_empty()) {
            (Some(member), true) => format!("discord:{member}"),
            (None, true) => format!("local:{}", self.name),
            _ => self.id.clone(),
        }
    }

    pub(super) fn caller(&self) -> Option<(i64, String)> {
        self.server.filter(|_| !self.id.is_empty()).map(|s| (s, self.id.clone()))
    }
}

/// `!banname`'s own rank, which a strike on a name takes too (decided 22 December 2026).
fn banname_rank() -> Rank {
    find_spec("banname").map_or(Rank::Admin, |spec| spec.rank)
}

/// Whether a word is a time after a player's name: 30m, 7d, perm.
fn timeish(word: &str) -> bool {
    is_time(word) || FOR_GOOD.iter().any(|w| word.eq_ignore_ascii_case(w)) || word.eq_ignore_ascii_case("never")
}

/// A mute's kind a form picked, as a request says it: " (voice only)", " (text only)"; nothing for both.
fn only_kind(kind: Option<MuteKind>) -> String {
    match kind {
        Some(MuteKind::Voice) => " (voice only)".to_owned(),
        Some(MuteKind::Text) => " (text only)".to_owned(),
        _ => String::new(),
    }
}

pub(super) fn joined(words: &[String]) -> String {
    let text = words.join(" ");
    let text = text.trim();
    let quoted = text.len() > 1
        && ((text.starts_with('"') && text.ends_with('"')) || (text.starts_with('\'') && text.ends_with('\'')));
    if quoted { text[1..text.len() - 1].trim().to_owned() } else { text.to_owned() }
}

impl Vergil {
    /// Who may run a command: the host's `command_ranks`, else its default.
    pub(super) fn needs(&mut self, cx: &Cx<'_>, name: &str, default: Rank) -> Needs {
        let ranks = self.db("the commands' ranks", cx.book.command_ranks());
        ranks.get(name).copied().unwrap_or(Needs::Rank(default))
    }

    /// Whether someone of `rank` may use a command, coming the way it came (`in_game`: typed in a game, where the
    /// commands kept out of the game are refused): `Ok(true)` as a request (a probationary moderator's acting command),
    /// `Ok(false)` as themselves; why not, in Vergil's words. The one check every way in passes: typed in game, from
    /// Discord, and the command a confirmer's `!confirm` runs (the audit of 4 December 2026: confirming ran any command
    /// with no rank check).
    pub(super) fn may_run(&mut self, cx: &Cx<'_>, rank: Rank, spec: &crate::command::Spec, in_game: bool) -> Result<bool, String> {
        let p = self.settings.prefix.clone();
        let word = spec.name;
        if in_game && NOT_IN_GAME.contains(&word) {
            // E4's placing (design/commands.md): an address typed in chat is read by everyone on
            return Err(format!("{p}{word} is for Discord, Huragok's window and its terminal: what it names (an address, say) would be read by everyone here."));
        }
        match self.needs(cx, word, spec.rank) {
            Needs::Off => Err(format!("{p}{word} is switched off here.")),
            // A probationary moderator's acting command is a request whenever they may use it at all: at a row of
            // moderator (D17), and at one the host lowered to probationary or below, which made it theirs to do
            // directly until a decision of 22 December 2026 (the audit of 7 December's design question 1, A).
            // A row above a moderator's is still above them
            Needs::Rank(needed) if rank == Rank::Probationary && needed <= Rank::Moderator && !looking(word) && spec.acts => Ok(true),
            Needs::Rank(Rank::Moderator) if rank == Rank::Probationary && !looking(word) => {
                Err(format!("{p}{word} is for moderators; on probation, the commands that name a player are requests."))
            }
            Needs::Rank(needed) if rank < needed && !(rank == Rank::Probationary && needed == Rank::Moderator) => {
                Err(format!("{p}{word} is for {} and up.", needed.plural()))
            }
            Needs::Rank(_) => Ok(false),
        }
    }

    /// A command typed in game.
    #[allow(clippy::too_many_arguments)] // who typed what, where
    pub(super) fn in_game(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, number: u32, rank: Rank, word: &str, rest: &str) {
        let (word, rest) = crate::command::same_as(word, rest);
        if RESERVED.contains(&word) {
            return;
        }
        let key = self.db("a player", cx.book.player(id)).map(|p| p.key);
        let mut caller = Caller {
            server: Some(server),
            id: id.to_owned(),
            name: name.to_owned(),
            number,
            rank,
            key,
            source: "command",
            member: None,
            kind: MuteKind::All,
            out: Vec::new(),
        };
        let p = self.settings.prefix.clone();
        if let Some(bot) = self.bot_commands.iter().find(|b| b.name == word).cloned() {
            self.bot_command(cx, &mut caller, &bot, rest);
            self.reply_to(&caller);
            return;
        }
        match find_spec(word) {
            None => caller.reply(format!("Unknown command {p}{word}. Type {p}help for commands.")),
            Some(spec) => {
                let request = match self.may_run(cx, rank, spec, true) {
                    Ok(request) => Some(request),
                    Err(why) => {
                        caller.reply(why);
                        None
                    }
                };
                if let Some(request) = request {
                    let used = (id.to_owned(), spec.name.to_owned());
                    let cooling = rank < Rank::Admin
                        && self.used.get(&used).is_some_and(|at| cx.clock.mono.duration_since(*at) < self.settings.command_cooldown);
                    if !cooling {
                        self.used.insert(used, cx.clock.mono);
                        self.log(Level::Debug, Some(server), "command", format!("{name} ({}) {} {p}{word} {rest}", rank.word(), if request { "asked for" } else { "ran" }));
                        if request {
                            self.request_of(cx, &mut caller, spec.name, rest);
                        } else {
                            self.run(cx, &mut caller, spec.name, rest);
                        }
                    }
                }
            }
        }
        self.reply_to(&caller);
    }

    /// What a command said, told to whoever typed it in game: a few lines at most.
    fn reply_to(&mut self, caller: &Caller) {
        let (Some(server), false) = (caller.server, caller.id.is_empty()) else { return };
        let mut lines: Vec<String> = caller.out.iter().flat_map(|text| crate::tag::wrap(text, CHAT_LINE)).collect();
        let limit = self.settings.max_reply_lines;
        if lines.len() > limit {
            let more = lines.len() - limit;
            lines.truncate(limit);
            lines.push(format!("…and {more} more lines"));
        }
        if lines.is_empty() {
            return;
        }
        let commands = lines.iter().map(|line| Line::new("tell", &[&caller.id, line], None)).collect();
        self.send(server, commands, None, false, Then::Nothing);
    }

    /// One command, run for `caller`.
    pub(super) fn run(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        match name {
            "help" => self.help(cx, c, rest),
            "strikes" => self.strikes(cx, c, rest),
            "respawn" => self.respawn(cx, c, rest),
            "stats" => self.stats_command(cx, c, rest),
            "season" => self.season_command(cx, c, rest),
            "newseason" => self.new_season(cx, c, rest),
            "endseason" => self.end_season(cx, c),
            "players" => self.players(cx, c, rest),
            "whois" => self.whois(cx, c, rest),
            "said" => self.said(cx, c, rest),
            "warn" | "mute" | "shadowmute" | "kick" | "ban" => self.moderate(cx, c, name, rest),
            "unmute" | "pardon" | "unban" => self.lift_command(cx, c, name, rest),
            "mutes" | "kicks" | "bans" => self.lists(cx, c, name, rest),
            "strike" => self.strike_command(cx, c, rest),
            "pardonplayer" => self.pardon_player(cx, c, rest),
            "rules" => self.rules_command(c, rest),
            "banword" => self.banword(cx, c, rest),
            "unbanword" => self.unbanword(cx, c, rest),
            "changebanword" => self.changebanword(cx, c, rest),
            "banname" => self.banname(cx, c, rest),
            "unbanname" => self.unbanname(cx, c, rest),
            "bannames" => self.bannames(c, rest),
            "novote" => self.novote(cx, c, rest),
            "allowvote" => self.allowvote(cx, c, rest),
            "novotes" => self.novotes(cx, c),
            "promote" | "demote" => self.promote(cx, c, name, rest),
            "admin" => self.admin(cx, c, rest),
            "roles" => self.roles(cx, c),
            "requests" => self.requests(cx, c),
            "confirm" => self.confirm(cx, c, rest),
            "deny" => self.deny(cx, c, rest),
            "restartserver" => self.restartserver(c, rest),
            "toggleglobal" | "toggleteam" | "toggleproxy" | "togglevoice" => self.toggle(cx, c, name, rest),
            "say" | "passvote" | "cancelvote" => self.pass_through(c, name, rest),
            "shuffle" => self.shuffle(cx, c),
            "balance" => self.balance_once(cx, c),
            "team" => self.team(cx, c, rest),
            "keepteam" => self.keepteam(cx, c, rest),
            "savegame" => self.save_game(cx, c),
            "cancelrestart" => self.cancel_restart(c),
            "sayall" => self.say_all(c, rest),
            "source" => self.source_command(c),
            "vpnallow" => self.vpn_allow(cx, c, rest),
            "vpnrevoke" => self.vpn_revoke(cx, c, rest),
            "checkip" => c.reply("An address is checked by Huragok's service: from Discord, the window (Moderation) or huragok vpn check <IP>."),
            "clearfindings" => self.clear_findings(cx, c, rest),
            _ => c.reply(format!("There's no {}{name}.", self.settings.prefix)),
        }
    }

    /// `!say`, `!passvote` and `!cancelvote`: the console's own command of the same name, sent as whoever typed it
    /// (so the server's announcement names them), and what the server answered told back to them.
    fn pass_through(&mut self, c: &mut Caller, name: &str, rest: &str) {
        let p = self.settings.prefix.clone();
        let Some(server) = c.server else {
            c.reply(format!("{p}{name} is for someone in a game."));
            return;
        };
        let text: String = rest.chars().filter(|ch| !ch.is_control()).collect();
        let text = text.trim();
        let args: Vec<&str> = match name {
            "say" if text.is_empty() => {
                c.reply(format!("Use: {p}say <text>"));
                return;
            }
            "say" => vec![text],
            _ => Vec::new(),
        };
        let line = Line::new(name, &args, Some(&c.name));
        self.send(server, vec![line], None, false, Then::Told { caller: c.caller() });
    }

    // ---- finding players -------------------------------------------------------------------------------------------

    fn picks_of(&mut self, cx: &Cx<'_>, c: &Caller) -> Vec<Candidate> {
        let key = c.picks_key();
        match self.picks.get(&key) {
            Some((at, entries)) if cx.clock.mono.duration_since(*at) <= super::PICKS_FOR => entries.clone(),
            _ => Vec::new(),
        }
    }

    /// Entries numbered @1, @2… for the caller, sticky: someone keeps their number in every list that names them.
    fn offer(&mut self, cx: &Cx<'_>, c: &Caller, entries: &[Candidate]) -> Vec<usize> {
        let mut have = self.picks_of(cx, c);
        if have.len() + entries.len() > 999 {
            have.clear();
        }
        let mut numbers = Vec::new();
        for entry in entries {
            match have.iter().position(|e| e.id == entry.id && !e.id.is_empty() || e.id.is_empty() && e.name == entry.name) {
                Some(at) => {
                    have[at] = entry.clone();
                    numbers.push(at + 1);
                }
                None => {
                    have.push(entry.clone());
                    numbers.push(have.len());
                }
            }
        }
        self.picks.insert(c.picks_key(), (cx.clock.mono, have));
        numbers
    }

    fn describe(&self, c: &Caller, candidate: &Candidate, handle: &str) -> String {
        let server = candidate.on.as_ref().map(|(_, name, _)| name.as_str()).unwrap_or("");
        let mut line = tag(&candidate.name, &candidate.id, handle, server, false);
        if candidate.on.is_none()
            && let Some(seen) = candidate.last_seen
            && c.rank.staff()
        {
            line.push_str(&format!(": seen {} ago", ago(self.clock_wall - seen)));
        }
        line
    }

    /// Several players could be meant: the caller gets each, and what to type.
    fn ask(&mut self, cx: &Cx<'_>, c: &mut Caller, about: &str, found: &[Candidate], alike: bool) {
        let shown: Vec<Candidate> = found.iter().take(crate::find::LISTED).cloned().collect();
        let away: Vec<Candidate> = shown.iter().filter(|cand| !cand.here(c.server)).cloned().collect();
        let numbers = self.offer(cx, c, &away);
        let mut lines = Vec::new();
        let mut at = 0;
        for cand in &shown {
            let handle = if cand.here(c.server) {
                format!("#{}", cand.on.as_ref().map_or(0, |(_, _, n)| *n))
            } else {
                at += 1;
                format!("@{}", numbers[at - 1])
            };
            lines.push(self.describe(c, cand, &handle));
        }
        let using = if away.is_empty() { "#number" } else if away.len() == shown.len() { "@number" } else { "#number or @number" };
        let head = if alike {
            format!("Nobody here is called {about}. {} like it; use the {using}:", if found.len() > 1 { "These look" } else { "This looks" })
        } else {
            format!("{about} could be {} players. Use the {using}:", found.len())
        };
        c.reply(std::iter::once(head).chain(lines).collect::<Vec<_>>().join("\n"));
        if found.len() > crate::find::LISTED {
            c.reply(format!("…and {} more: a longer name or the ID narrows it.", found.len() - crate::find::LISTED));
        }
    }

    /// The player a line names first, however many words their name has, and the words after them. `None` after
    /// telling the caller why nobody.
    pub(super) fn target(&mut self, cx: &Cx<'_>, c: &mut Caller, text: &str, scope: Scope, start: bool, follows: &dyn Fn(&str) -> bool) -> Option<(Candidate, String, Vec<String>)> {
        let on = self.roster();
        let picks = self.picks_of(cx, c);
        let prefix = self.settings.prefix.clone();
        let roster = Roster { here: c.server, on: &on, seen: &cx.book, picks: &picks, prefix: &prefix };
        let (reference, rest) = match split(text, &roster, follows) {
            Split::Named(reference, rest) => (reference, rest),
            Split::Ask { about, found } => {
                self.ask(cx, c, &about, &found, false);
                return None;
            }
        };
        let tag_of = |cand: &Candidate| tag(&cand.name, &cand.id, "", cand.on.as_ref().map_or("", |(_, s, _)| s.as_str()), false);
        match find(&reference, &roster, scope, start, &tag_of) {
            Found::One(candidate, picked) => {
                if picked.starts_with('@') {
                    // used: they stay a while longer
                    if let Some(entry) = self.picks.get_mut(&c.picks_key()) {
                        entry.0 = cx.clock.mono;
                    }
                }
                Some((candidate, picked, rest))
            }
            Found::Ask { about, found, alike } => {
                self.ask(cx, c, &about, &found, alike);
                None
            }
            Found::Nobody(why) => {
                c.reply(why);
                None
            }
        }
    }

    /// Why the caller can't act on this player (`None` when they can): nobody acts on their own rank or above, the host
    /// and faculty excepted (`rank::may_act_on`). Ranks follow the player ID, so this holds for someone who isn't on
    /// too.
    pub(super) fn outranks(&mut self, cx: &Cx<'_>, c: &Caller, target: &Candidate) -> Option<String> {
        let rank = self.rank(cx, &target.id);
        crate::rank::outranked(c.rank, rank, &self.shown(target, "", c.server))
    }

    /// Whether this player is the caller: by their player ID in game; from Discord, where the caller has no ID, by the
    /// player their account is linked to (`Caller::key`). The host over the local connection is nobody's player. Until
    /// the audit of 4 December 2026 only the ID was compared, so from Discord nothing was ever "your own".
    pub(super) fn is_self(&mut self, cx: &Cx<'_>, c: &Caller, id: &str) -> bool {
        if !c.id.is_empty() && c.id.eq_ignore_ascii_case(id) {
            return true;
        }
        c.key.is_some_and(|key| self.db("a player", cx.book.player(id)).is_some_and(|p| p.key == key))
    }

    /// Why the caller can't lift this (`None` when they can). Whoever may use the lifting command may lift it,
    /// whoever gave it (decided 2 December 2026, D26: anyone who may unban lifts any ban,
    /// and everything is logged; it was the giver's rank from 2 November 2026). Nobody lifts what's on themselves.
    fn lift_refused(&mut self, cx: &Cx<'_>, c: &Caller, id: &str, what: &str) -> Option<String> {
        self.is_self(cx, c, id).then(|| format!("you can't lift your own {what}."))
    }

    /// A player as the caller reads them: with the handle typed, the server they're on.
    pub(super) fn shown(&self, target: &Candidate, picked: &str, here: Option<i64>) -> String {
        let handle = match (&target.on, picked.is_empty()) {
            (Some((server, _, number)), true) if Some(*server) == here => format!("#{number}"),
            _ => picked.to_owned(),
        };
        tag(&target.name, &target.id, &handle, target.on.as_ref().map_or("", |(_, s, _)| s.as_str()), false)
    }

    // ---- looking ---------------------------------------------------------------------------------------------------

    fn help(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        if let Some(spec) = find_spec(rest.trim().trim_start_matches(p.as_str())) {
            c.reply(format!("{p}{} {}: {}", spec.name, spec.usage, spec.help).replace("  ", " "));
            return;
        }
        let asked = rest.trim().trim_start_matches(p.as_str()).to_lowercase();
        if let Some(bot) = self.bot_commands.iter().find(|b| b.name == asked) {
            c.reply(format!("{p}{} {}: {}", bot.name, bot.usage, bot.help).replace("  ", " "));
            return;
        }
        let mut yours = Vec::new();
        let in_game = c.server.is_some() && !c.id.is_empty();
        for spec in COMMANDS.iter().filter(|spec| spec.later.is_none() && !(in_game && NOT_IN_GAME.contains(&spec.name))) {
            let ok = match self.needs(cx, spec.name, spec.rank) {
                Needs::Off => false,
                Needs::Rank(needed) => c.rank >= needed || (c.rank == Rank::Probationary && needed == Rank::Moderator),
            };
            if ok {
                yours.push(format!("{p}{}", spec.name));
            }
        }
        for bot in self.bot_commands.clone() {
            let ok = match self.needs(cx, bot.name, bot.rank) {
                Needs::Off => false,
                Needs::Rank(needed) => c.rank >= needed,
            };
            if ok {
                yours.push(format!("{p}{}", bot.name));
            }
        }
        c.reply(format!("Your commands: {}. {p}help <command> says what one does.", yours.join(" ")));
    }

    fn strikes(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let (id, name, picked) = if rest.trim().is_empty() {
            if c.id.is_empty() {
                c.reply("Name a player.");
                return;
            }
            (c.id.clone(), c.name.clone(), String::new())
        } else {
            if c.rank < Rank::Moderator && c.rank != Rank::Probationary {
                c.reply(format!("You can only see your own strikes: type {}strikes", self.settings.prefix));
                return;
            }
            let Some((target, picked, _)) = self.target(cx, c, rest, Scope::Seen, true, &|_| false) else { return };
            (target.id, target.name, picked)
        };
        c.reply(self.strikes_text(cx, &id, &name, &picked));
    }

    /// "Bravo 1a2b3c4d: slurs: strike 2 of 3, next: kicked for 1 hour. Muted (…): 20 minutes left."
    pub(super) fn strikes_text(&mut self, cx: &Cx<'_>, id: &str, name: &str, picked: &str) -> String {
        let now = cx.clock.wall;
        let key = self.db("a player", cx.book.player(id)).map(|p| p.key).unwrap_or(0);
        let rows = self.strike_rows(cx, key);
        let entries = if key == 0 { Vec::new() } else { self.db("the strikes", cx.book.strikes_of(key)) };
        let mut lines = Vec::new();
        for rule in self.rules.rules() {
            let count = live_strikes(&rows, rule.id, now, self.settings.forget, false);
            if count > 0 {
                // What their last strike did, where the rule has changed since and says otherwise now
                let last = entries.iter().rev().find(|s| s.rule == rule.id && !s.pardoned && !s.dry_run);
                let then = last.and_then(|s| {
                    let did = s.does?;
                    let now_does = match rule.next(u32::try_from(s.step - 1).unwrap_or(0)) {
                        Next::Strike { does, .. } => Some(does),
                        Next::Report => None,
                    };
                    (now_does != Some(did)).then(|| format!(" (the last {}, before the rule changed)", did.describe()))
                });
                lines.push(format!("{}: {}{}, next: {}", rule.name, rule.strike_text(count), then.unwrap_or_default(), rule.next(count).describe()));
            }
        }
        let mutes = if key == 0 { Vec::new() } else { self.db("the mutes", cx.book.mutes_of(key, now)) };
        let muted = mutes.iter().max_by_key(|m| m.end_key()).map(|m| {
            let left = if m.waiting() {
                m.duration.map_or_else(|| "for good once they're back".to_owned(), |d| format!("{} once they're back", describe_left(d)))
            } else {
                Self::left_text(m.ends, now)
            };
            format!(" {} (by {}): {left}.", capital(&m.how.said()), m.by_name)
        });
        let who = tag(name, id, picked, "", false);
        format!("{who}: {}{}", if lines.is_empty() { "no strikes.".to_owned() } else { lines.join("; ") }, muted.unwrap_or_default())
    }

    /// `!players [name | server | all]`, and Vergil's search (P11): `!players team:red`, `!players server:alpha tag:LZ`,
    /// a name a typo or two away (said so). A `server:` term looks on every server.
    fn players(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let wanted = rest.trim().to_lowercase();
        let terms = crate::search::terms(rest);
        let named_server = self.servers.values().find(|s| s.connected && !wanted.is_empty() && s.name.to_lowercase() == wanted).map(|s| s.id);
        let any_server = terms.iter().any(|t| t.field == Some(crate::search::Field::Server));
        let servers: Vec<i64> = if wanted == "all" || c.server.is_none() || any_server {
            self.connected_servers()
        } else if let Some(server) = named_server {
            vec![server]
        } else {
            c.server.into_iter().collect()
        };
        let filter = if self.servers.values().any(|s| s.name.to_lowercase() == wanted) || wanted == "all" { Vec::new() } else { terms };
        let mut away = Vec::new();
        let mut lines = Vec::new();
        for server in &servers {
            let Some(view) = self.servers.get(server) else { continue };
            let mut on: Vec<(usize, &super::Player)> = view
                .players
                .values()
                .filter_map(|p| {
                    let searched = crate::search::Searched {
                        name: &p.name,
                        names: &[],
                        tag: p.service_tag.as_deref().unwrap_or(""),
                        team: p.team.as_deref().unwrap_or(""),
                        server: &view.name,
                        id: &p.id,
                    };
                    crate::search::score(&filter, &searched).map(|score| (score, p))
                })
                .collect();
            on.sort_by_key(|(score, p)| (*score, p.number));
            for (score, p) in on {
                let near = if score > 0 { " (near the name)" } else { "" };
                if Some(*server) == c.server {
                    lines.push(format!("{} {}{near}", tag(&p.name, &p.id, &format!("#{}", p.number), "", false), if p.muted { "(muted)" } else { "" }).trim_end().to_owned());
                } else {
                    away.push(Candidate { id: p.id.clone(), name: p.name.clone(), on: Some((view.id, view.name.clone(), p.number)), last_seen: None });
                }
            }
        }
        let numbers = self.offer(cx, c, &away);
        for (cand, number) in away.iter().zip(numbers) {
            lines.push(self.describe(c, cand, &format!("@{number}")));
        }
        if lines.is_empty() {
            c.reply(if filter.is_empty() { "Nobody is on." } else { "Nobody on matches that." });
        } else {
            c.reply(format!("{} on:\n{}", lines.len(), lines.join("\n")));
        }
    }

    fn whois(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((target, picked, _)) = self.target(cx, c, rest, Scope::Seen, true, &|_| false) else { return };
        let now = cx.clock.wall;
        let Some(row) = self.db("a player", cx.book.player(&target.id)) else {
            c.reply(format!("{} has never been seen here.", self.shown(&target, &picked, c.server)));
            return;
        };
        let mut lines = vec![format!(
            "{}: {}, first seen {} ago, last {} ago, {} visits",
            self.shown(&target, &picked, c.server),
            self.rank(cx, &target.id).said(),
            ago(now - row.first_seen),
            ago(now - row.last_seen),
            row.visits
        )];
        let names = self.db("the names", cx.book.names_of(row.key));
        if names.len() > 1 {
            lines.push(format!("Names: {}", names.join(", ")));
        }
        let mut current = Vec::new();
        for standing in self.db("what's in force", cx.book.standing_on(&["ban", "kick"], &target.id, now)) {
            let left = standing.expires.map_or_else(|| "for good".to_owned(), |e| format!("{} left", ago(e - now)));
            let what = if standing.kind == "ban" { "banned" } else { "kicked" };
            current.push(format!("{what} by {} ({left}){}", standing.by_name, if standing.reason.is_empty() { String::new() } else { format!(": {}", plain_kick_reason(&standing.reason)) }));
        }
        let mutes = self.db("the mutes", cx.book.mutes_of(row.key, now));
        if let Some(m) = mutes.iter().max_by_key(|m| m.end_key()) {
            current.push(format!("{} by {} ({})", m.how.said(), m.by_name, if m.waiting() { "once they're back".to_owned() } else { Self::left_text(m.ends, now) }));
        }
        if let Some(nv) = self.db("the votes taken away", cx.book.no_votes(now)).into_iter().find(|r| r.player == row.key) {
            current.push(format!("can't call votes, {} (by {})", nv.until.map_or_else(|| "for good".to_owned(), |u| format!("{} more", ago(u - now))), nv.by_name));
        }
        if !current.is_empty() {
            lines.push(format!("Now: {}", current.join("; ")));
        }
        let counts = self.db("the ledger", cx.book.counts_of(row.key));
        if !counts.is_empty() {
            lines.push(format!("Record: {}", counts.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", ")));
        }
        lines.push(self.strikes_text(cx, &target.id, &target.name, &picked));
        for action in self.db("the ledger", cx.book.actions_of(row.key, 3)) {
            // A staff command's row (E4, E5) is said as what it was, never as a warning
            let kind = match Kind::parse(&action.kind) {
                Some(kind) => shown_kind(kind, action.duration),
                None => staff_kind(&action.kind),
            };
            let reason = plain_kick_reason(&action.reason);
            // An event rule's act is said as a rule's (its reason names the rule), never as Huragok's or a person's
            let by = match &action.by_member {
                Some(_) => format!("{} (from Discord)", action.by_name),
                None => crate::action::shown_by(&action.source, &action.by_name),
            };
            lines.push(format!("{} ago: {kind} by {by}{}{}", ago(now - action.time), if reason.is_empty() { String::new() } else { format!(": {reason}") }, if action.dry_run { " (dry run)" } else { "" }));
        }
        c.reply(lines.join("\n"));
    }

    fn said(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((target, picked, words)) = self.target(cx, c, rest, Scope::Seen, true, &|w| w.parse::<usize>().is_ok()) else { return };
        let count = words.first().and_then(|w| w.parse::<usize>().ok()).unwrap_or(5).clamp(1, 20);
        let key = self.db("a player", cx.book.player(&target.id)).map(|p| p.key).unwrap_or(0);
        let lines = self.db("chat", cx.book.said(key, count));
        if lines.is_empty() {
            c.reply(format!("{} has said nothing in the last 30 days.", self.shown(&target, &picked, c.server)));
            return;
        }
        let now = cx.clock.wall;
        let mut out = vec![format!("{} said:", self.shown(&target, &picked, c.server))];
        for (time, server, text) in lines.into_iter().rev() {
            out.push(format!("{} ago{}: {text}", ago(now - time), server.map(|s| format!(" on {}", self.server_name(s))).unwrap_or_default()));
        }
        c.reply(out.join("\n"));
    }

    // ---- acting ----------------------------------------------------------------------------------------------------

    /// `!warn`, `!mute`, `!shadowmute`, `!kick`, `!ban`. A mute's kind comes from a form (`c.kind`), never from what's
    /// typed: in game `!mute` and `!shadowmute` take a player, a time and a reason, nothing else ("adding arguments to
    /// commands confuses my admins and moderators", decided 3 December 2026).
    fn moderate(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let scope = match name {
            "warn" => Scope::Any,
            "kick" => Scope::Any,
            _ => Scope::Seen,
        };
        let Some((target, picked, words)) = self.target(cx, c, rest, scope, false, &timeish) else { return };
        if let Some(why) = self.outranks(cx, c, &target) {
            c.reply(why);
            return;
        }
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let how = match name {
            "mute" => MuteHow { kind: c.kind, shadow: false },
            "shadowmute" => MuteHow { kind: c.kind, shadow: true },
            _ => MuteHow::default(),
        };
        let name = if name == "shadowmute" { "mute" } else { name };
        let words = words.as_slice();
        let (given, reason_words) = if name == "warn" { (Given::Nothing, words) } else {
            match time_first(words) {
                Ok(found) => found,
                Err(why) => {
                    c.reply(why.to_string());
                    return;
                }
            }
        };
        let reason = joined(&reason_words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>());
        let who = self.shown(&target, &picked, c.server);
        let on = target.on.is_some();
        let (kind, duration, starts) = match (name, given) {
            ("warn", _) => (Kind::Warn, None, Starts::Now),
            ("mute", Given::For(t)) => (Kind::Mute, Some(t), if on { Starts::Now } else { Starts::WhenBack }),
            ("mute", _) => (Kind::Mute, None, if on { Starts::Now } else { Starts::WhenBack }),
            ("kick", Given::ForGood) => {
                // A kick for good is a ban, and takes the rank a ban does
                let needs = self.needs(cx, "ban", Rank::Admin);
                if !matches!(needs, Needs::Rank(r) if c.rank >= r) {
                    c.reply(format!("A kick for good is a ban: {}ban is for {} and up.", self.settings.prefix, match needs { Needs::Rank(r) => r.plural(), Needs::Off => "nobody".to_owned() }));
                    return;
                }
                (Kind::Ban, None, Starts::Now)
            }
            ("kick", Given::For(t)) => {
                if c.rank < Rank::Admin && t > self.settings.kick_at_most {
                    c.reply(format!("A moderator's kick lasts {} at most: an admin can make it longer.", describe_time(self.settings.kick_at_most)));
                    return;
                }
                (Kind::Ban, Some(t), Starts::Now)
            }
            ("kick", Given::Nothing) => {
                if !on {
                    c.reply(format!("{who} isn't on any server now, so there's nobody to kick: a time keeps them off every server as they join (the same {}kick, with a time after them: 30m).", self.settings.prefix));
                    return;
                }
                (Kind::Kick, None, Starts::Now)
            }
            ("ban", Given::For(t)) => (Kind::Ban, Some(t), Starts::Now),
            (_, _) => (Kind::Ban, None, Starts::Now),
        };
        let rank = self.rank(cx, &target.id);
        let dry = self.settings.all_dry;
        let done = self.act(cx, Act {
            kind,
            id: target.id.clone(),
            name: target.name.clone(),
            duration,
            reason,
            told: None,
            by: c.actor(),
            source: c.source,
            evidence: None,
            server: c.server,
            dry,
            picked_as: picked.clone(),
            caller: c.caller(),
            starts,
            quiet: false,
            how,
        });
        let lasting = duration.map(|d| format!(" for {}", describe_time(d))).unwrap_or_default();
        let muted = how.said();
        if dry {
            let what = if kind == Kind::Mute && !how.plain() { format!("{} ", muted.replace("muted", "mute")) } else { format!("{} ", shown_kind(kind, duration.map(|d| d as i64))) };
            c.reply(format!("Dry run: would {what}{who}{}", if kind == Kind::Warn { "." } else { " on every server." }));
            return;
        }
        let case = done.action.map(|n| format!(" (case {n})")).unwrap_or_default();
        let note = if how.note().is_empty() { String::new() } else { format!(" ({})", how.note()) };
        // Mutes stack: one given on top of one already on adds its time, said with what's left in all
        let stacked = match done.muted {
            Some((ends, true)) => {
                let left = ends.map_or_else(|| "they stay muted until someone unmutes them".to_owned(), |e| format!("{} left in all", describe_time((e - cx.clock.wall).max(1) as u64)));
                format!(", added to the mute already on: {left}")
            }
            _ => String::new(),
        };
        c.reply(match (kind, duration) {
            (Kind::Warn, _) => format!("{who} is warned: only they read it{}.", if on { "" } else { " (as they next join)" }),
            (Kind::Mute, _) if !on => format!("{who} isn't on now: {muted} on every server as they next join{}{note}.", duration.map_or_else(|| ", until someone unmutes them".to_owned(), |d| format!(", for {} from then (added to any mute of theirs still on)", describe_time(d)))),
            (Kind::Mute, _) => format!("{who} is {muted} on every server{}{case}{note}{stacked}.", if lasting.is_empty() { " until someone unmutes them".to_owned() } else { lasting }),
            (Kind::Kick, _) => format!("{who} is kicked off every server: 10 minutes the first time, longer each time after{case}."),
            (Kind::Ban, Some(d)) => format!("{who} is kicked off every server for {}: the server tells them how long is left each time they try to join{case}.", describe_time(d)),
            _ => format!("{who} is banned from every server for good{case}."),
        });
        if kind == Kind::Ban && duration.is_none() && matches!(rank, Rank::Member | Rank::Probationary | Rank::Moderator | Rank::Admin) {
            c.reply(format!("Their {} rank goes with the ban.", rank.said()));
        }
    }

    /// `!unmute`, `!pardon` (let back from a kick), `!unban`.
    fn lift_command(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let text = rest.trim();
        if text.is_empty() {
            c.reply(format!("Use: {}{name} {}", self.settings.prefix, find_spec(name).map_or("", |s| s.usage)));
            return;
        }
        let in_game = c.server.is_some() && !c.id.is_empty();
        // An address is its first word, whatever follows (a reason from `huragok unban <address> --reason …`, quoted:
        // read as a player's name before, "nobody called that"; part A's N2, decided 22 December 2026). A
        // quoted name starting with one stays a name
        let first = text.split_whitespace().next().unwrap_or_default();
        let address = first.parse::<std::net::IpAddr>().ok().map(|_| first);
        // The words after who's lifted are its reason, kept on the ledger as a mute's or a ban's is (the window's fixer's
        // N2, 23 December 2026: `huragok unban X --reason y` and the card's Reason were dropped)
        let (id, display, picked, reason) = if name == "unban"
            && let Some(address) = address
        {
            if in_game {
                // An address typed in game chat is read by everyone on: in game an address is lifted by its @number
                // from !bans (decided 22 December 2026; the audit of 7 December's design question 3, A)
                let p = self.settings.prefix.clone();
                c.reply(format!("In game an address is lifted by its @number, never typed where everyone reads it: {p}bans lists them, then {p}unban @number."));
                return;
            }
            let after: Vec<String> = text.split_whitespace().skip(1).map(str::to_owned).collect();
            (address.to_owned(), "that address".to_owned(), String::new(), joined(&after))
        } else {
            let Some((target, picked, after)) = self.target(cx, c, text, Scope::Seen, true, &|_| false) else { return };
            let reason = joined(&after);
            if target.id.is_empty() {
                // An address's ban or kick picked by its @number from !bans or !kicks: the address is what's lifted.
                // Anything else with no player ID (a banned name's @number) has nobody to lift (the audit of 7
                // December 2026, A5: it lifted nothing, made a player with an empty ID and said "unbanned")
                if name != "unmute" && target.name.parse::<std::net::IpAddr>().is_ok() {
                    (target.name, "that address".to_owned(), picked, reason)
                } else {
                    c.reply(format!("{picked} names no player to {}.", if name == "pardon" { "let back" } else { name }));
                    return;
                }
            } else {
                let display = self.shown(&target, &picked, c.server);
                (target.id, display, picked, reason)
            }
        };
        let (kind, what) = match name {
            "unmute" => (Kind::Unmute, "mute"),
            "pardon" => (Kind::Pardon, "kick"),
            _ => (Kind::Unban, "ban"),
        };
        if is_player_id(&id)
            && let Some(why) = self.lift_refused(cx, c, &id, what)
        {
            c.reply(format!("Not {}: {why}", if name == "pardon" { "let back".to_owned() } else { format!("{name}ned").replace("unmutened", "unmuted") }));
            return;
        }
        let now = cx.clock.wall;
        if kind == Kind::Pardon && self.db("what's in force", cx.book.standing_on(&["kick"], &id, now)).is_empty() {
            c.reply(format!("{display} isn't kept off by a kick now."));
            return;
        }
        if kind == Kind::Unban && self.db("what's in force", cx.book.standing_on(&["ban", "kick"], &id, now)).is_empty() {
            // Not on Huragok's list: a server's own may still have it (an admin's /ban of a fellow admin), so it's sent
            c.reply(format!("{display} isn't banned on Huragok's list; the unban goes to every server's own all the same."));
        }
        let name_of = if is_player_id(&id) { self.db("a player", cx.book.player(&id)).map(|p| p.name).unwrap_or_default() } else { String::new() };
        let dry = self.settings.all_dry;
        let done = self.act(cx, Act {
            kind,
            id: id.clone(),
            name: name_of,
            duration: None,
            reason,
            told: None,
            by: c.actor(),
            source: c.source,
            evidence: None,
            server: c.server,
            dry,
            picked_as: picked,
            caller: c.caller(),
            starts: Starts::Now,
            quiet: true,
            how: MuteHow::default(),
        });
        let case = done.action.map(|n| format!(" (case {n})")).unwrap_or_default();
        c.reply(match (dry, kind) {
            (true, _) => format!("Dry run: would {} {display}.", shown_kind(kind, None)),
            (_, Kind::Unmute) => format!("{display} is unmuted on every server{case}."),
            (_, Kind::Pardon) => format!("{display} is let back on every server{case}."),
            _ => format!("{display} is unbanned on every server{case}."),
        });
    }

    /// `!mutes`, `!kicks`, `!bans`: what's in force, newest first, with @numbers to lift each by.
    fn lists(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let now = cx.clock.wall;
        let filter = plain(rest);
        let mut entries: Vec<(Candidate, String)> = Vec::new();
        match name {
            "mutes" => {
                for m in self.db("the mutes", cx.book.mutes(now)).into_iter().rev() {
                    let Some(p) = self.db("a player", cx.book.player_at(m.player)) else { continue };
                    let left = if m.waiting() { "once they're back".to_owned() } else { Self::left_text(m.ends, now) };
                    let why = if m.reason.is_empty() || m.by_name == self.settings.name { String::new() } else { format!(": {}", m.reason) };
                    entries.push((self.candidate(&p.id, &p.name, p.last_seen), format!("{} by {} ({left}){why}", m.how.said(), m.by_name)));
                }
            }
            _ => {
                let kinds: &[&str] = if name == "kicks" { &["kick"] } else { &["ban", "kick"] };
                for kind in kinds {
                    for row in self.db("what's in force", cx.book.standing(kind, now)).into_iter().rev() {
                        if name == "bans" && row.kind == "kick" && row.plain_kick {
                            continue;
                        }
                        let left = row.expires.map_or_else(|| "for good".to_owned(), |e| format!("{} left", ago(e - now)));
                        let what = if row.kind == "ban" { "banned" } else { "kicked" };
                        let why = plain_kick_reason(&row.reason);
                        let label = format!("{what} {} ago by {} ({left}){}", ago(now - row.since), row.by_name, if why.is_empty() { String::new() } else { format!(": {why}") });
                        let cand = match &row.player_id {
                            Some(id) => self.candidate(id, &row.name, row.since),
                            None => Candidate { id: String::new(), name: row.ip.clone().unwrap_or_default(), on: None, last_seen: None },
                        };
                        entries.push((cand, label));
                    }
                }
            }
        }
        // In game an address is never said, nor found by what's typed (decided 22 December 2026): "an
        // address (@3)" in game; the window and Discord's staff say it
        let in_game = c.server.is_some() && !c.id.is_empty();
        entries.retain(|(cand, _)| filter.is_empty() || (!(in_game && cand.id.is_empty()) && plain(&cand.name).contains(&filter)));
        if entries.is_empty() {
            c.reply(match name {
                "mutes" => "Nobody is muted.",
                "kicks" => "Nobody is kept off by a kick now.",
                _ => "Nobody is banned.",
            });
            return;
        }
        let shown: Vec<(Candidate, String)> = entries.into_iter().take(LISTED).collect();
        let numbers = self.offer(cx, c, &shown.iter().map(|(cand, _)| cand.clone()).collect::<Vec<_>>());
        let mut lines = Vec::new();
        for ((cand, label), number) in shown.iter().zip(numbers) {
            let named = match (cand.id.is_empty(), in_game) {
                (true, true) => format!("an address (@{number})"),
                (true, false) => format!("{} (@{number})", cand.name),
                _ => self.describe(c, cand, &format!("@{number}")),
            };
            lines.push(format!("{named}: {label}"));
        }
        let lift = match name {
            "mutes" => "unmute",
            "kicks" => "pardon",
            _ => "unban",
        };
        lines.push(format!("{}{lift} @number lifts one.", self.settings.prefix));
        c.reply(lines.join("\n"));
    }

    fn candidate(&self, id: &str, name: &str, last_seen: i64) -> Candidate {
        let on = self.on(id).into_iter().next().map(|(s, p)| (s, self.server_name(s), p.number));
        Candidate { id: id.to_owned(), name: name.to_owned(), on, last_seen: Some(last_seen) }
    }

    // ---- strikes ---------------------------------------------------------------------------------------------------

    fn strike_command(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let rules: Vec<String> = self.rules.rules().iter().map(|r| r.name.clone()).collect();
        let follows = |word: &str| word == "name" || rules.iter().any(|r| plain(r) == plain(word) || plain(r) == format!("{}s", plain(word)));
        let Some((target, picked, words)) = self.target(cx, c, rest, Scope::Seen, false, &follows) else { return };
        let p = self.settings.prefix.clone();
        let Some(rule_word) = words.first().cloned() else {
            c.reply(format!("Use: {p}strike <player> <list | name> [note]. The lists: {}.", self.strike_rules().join(", ")));
            return;
        };
        if let Some(why) = self.outranks(cx, c, &target) {
            c.reply(why);
            return;
        }
        let note = joined(&words[1..]);
        if rule_word.eq_ignore_ascii_case("name") {
            // A name banned by strike takes !banname's rank: its row as the host set it, switched off included (D45;
            // the audit of 7 December 2026, A4, found it banned names whatever the row said), and its own by default,
            // an admin's (decided 22 December 2026: it was any moderator's)
            let refused = match self.needs(cx, "banname", banname_rank()) {
                Needs::Off => Some(format!("{p}banname is switched off here.")),
                Needs::Rank(needed) if c.rank < needed => Some(format!("{p}banname is for {} and up.", needed.plural())),
                Needs::Rank(_) => None,
            };
            if let Some(why) = refused {
                c.reply(format!("A strike on a name bans it: {why}"));
                return;
            }
            self.ban_a_name(cx, c, &target.name, &format!("struck by {}", c.name), Some(&target));
            return;
        }
        let Some(rule) = self.rules.called(&rule_word).cloned() else {
            c.reply(format!("There's no list called {rule_word}. The lists: {}.", self.strike_rules().join(", ")));
            return;
        };
        if rule.report_only {
            c.reply(format!("The {} list only reports (a ticket for the staff): a strike on it would do nothing.", rule.name));
            return;
        }
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
        let rows = self.strike_rows(cx, key);
        // A staff strike is never a server's Vergil setting: dry only while all of Huragok is (decided 21 November 2026)
        let dry = self.settings.all_dry;
        let previous = live_strikes(&rows, rule.id, cx.clock.wall, self.settings.forget, dry);
        let Next::Strike { number, does, then } = rule.next(previous) else { return };
        if does == crate::rules::Does::Ban {
            // A strike that bans takes !ban's rank as the host set it (D45; the audit of 7 December 2026, A4: it was an
            // admin's, fixed, whatever !ban's row said): below it, it goes to that rank as a request, as a probationary
            // moderator's requests do; switched off, nobody bans by strike
            match self.needs(cx, "ban", Rank::Admin) {
                Needs::Off => {
                    c.reply(format!("A strike on {} now bans for good, and {p}ban is switched off here: nothing was done.", rule.name));
                    return;
                }
                Needs::Rank(needed) if c.rank < needed && needed <= Rank::Admin => {
                    let words: Vec<String> = std::iter::once(rule.name.clone()).chain(words[1..].iter().cloned()).collect();
                    self.make_request(cx, c, "strike", &target, &words, needed);
                    return;
                }
                Needs::Rank(needed) if c.rank < needed => {
                    // A request goes to an admin at most: above that, it's refused as !ban itself is
                    c.reply(format!("A strike on {} now bans for good: {p}ban is for {} and up.", rule.name, needed.plural()));
                    return;
                }
                Needs::Rank(_) => {}
            }
        }
        let evidence = if note.is_empty() { format!("{p}strike by {}", c.name) } else { format!("{p}strike by {}: {note}", c.name) };
        let struck = self.strike(cx, Striking {
            server: c.server,
            id: target.id.clone(),
            name: target.name.clone(),
            rule: rule.id,
            number,
            does,
            then,
            source: c.source,
            evidence,
            by: Some((c.actor(), note)),
            dry,
            picked_as: picked.clone(),
            caller: c.caller(),
        });
        let who = self.shown(&target, &picked, c.server);
        let tail = if dry {
            " (dry run: nothing done)"
        } else if struck.away {
            " (they're not on: nobody to kick; the strike counts)"
        } else if struck.waiting && target.on.is_none() {
            " (they're not on: muted as they next join)"
        } else {
            ""
        };
        c.reply(format!("{who}: {} on {}: {} on every server{tail}.", rule.strike_text(number), rule.name, does.describe()));
    }

    /// The lists a strike can be given on: not one that only reports.
    pub(super) fn strike_rules(&self) -> Vec<String> {
        self.rules.rules().iter().filter(|r| !r.report_only).map(|r| r.name.clone()).collect()
    }

    fn pardon_player(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let names: Vec<String> = self.rules.rules().iter().map(|r| r.name.clone()).chain(self.retired.iter().map(|(_, n)| n.clone())).collect();
        let follows = |word: &str| word.eq_ignore_ascii_case("all") || names.iter().any(|n| plain(n) == plain(word));
        let Some((target, picked, words)) = self.target(cx, c, rest, Scope::Seen, false, &follows) else { return };
        let who = self.shown(&target, &picked, c.server);
        // A lift, as !unmute, !pardon and !unban are: anyone's who may use it, never on their own (D26; the audit of
        // 4 December 2026 found it had no such check)
        if let Some(why) = self.lift_refused(cx, c, &target.id, "strikes") {
            c.reply(format!("Not cleared: {why}"));
            return;
        }
        let (rule, reason) = match words.first() {
            None => (None, String::new()),
            Some(word) if word.eq_ignore_ascii_case("all") => (None, joined(&words[1..])),
            Some(word) => match self.rules.called(word).map(|r| r.id).or_else(|| self.retired.iter().find(|(_, n)| plain(n) == plain(word)).map(|(id, _)| *id)) {
                Some(id) => (Some(id), joined(&words[1..])),
                None => {
                    // A word that isn't a list is refused, and a near miss asked about ("did you mean")
                    let near = names.iter().find(|n| crate::engine::commands::near(n, word)).cloned();
                    c.reply(match near {
                        Some(near) => format!("There's no list called {word}: did you mean {near}? Or 'all'."),
                        None => format!("There's no list called {word}. The lists: {}; or 'all'.", names.join(", ")),
                    });
                    return;
                }
            },
        };
        let now = cx.clock.wall;
        let Some(row) = self.db("a player", cx.book.player(&target.id)) else {
            c.reply(format!("{who} has no strikes."));
            return;
        };
        let pardoned = self.db("the strikes", cx.book.pardon_strikes(row.key, rule, &c.name, now));
        if pardoned.is_empty() {
            c.reply(format!("{who} has no strikes{} to clear.", rule.map(|_| " on that list").unwrap_or_default()));
            return;
        }
        // Lift only what Vergil's strikes did: their mutes; a ban or kick only if nobody else's stands (`automod.py:1782`)
        let mut lifted = Vec::new();
        for strike in &pardoned {
            if let Some(action) = strike.action {
                let result = cx.book.lift_mutes_of(action, &c.name, now);
                if self.db("a mute lifted", result) > 0 && !lifted.contains(&"mute") {
                    lifted.push("mute");
                }
            }
        }
        let standing = self.db("what's in force", cx.book.standing_on(&["ban", "kick"], &target.id, now));
        let ours: Vec<i64> = pardoned.iter().filter_map(|s| s.action).collect();
        let others = standing.iter().any(|r| r.action.is_none_or(|a| !ours.contains(&a)));
        let theirs = standing.iter().any(|r| r.action.is_some_and(|a| ours.contains(&a)));
        if theirs && !others {
            // A ban or timed kick is the server's ban, lifted by unban; a plain kick is the server's own kick block,
            // which only a let-back (pardon) lifts (the audit of 7 December 2026, A10: unban left them out)
            let lasting = standing.iter().any(|r| !r.plain_kick);
            let plain = standing.iter().any(|r| r.plain_kick);
            let dry = self.settings.all_dry;
            for kind in [Kind::Unban, Kind::Pardon] {
                if (kind == Kind::Unban && !lasting) || (kind == Kind::Pardon && !plain) {
                    continue;
                }
                self.act(cx, Act {
                    kind,
                    id: target.id.clone(),
                    name: target.name.clone(),
                    duration: None,
                    reason: if reason.is_empty() { "strikes cleared".to_owned() } else { reason.clone() },
                    told: None,
                    by: c.actor(),
                    source: c.source,
                    evidence: None,
                    server: c.server,
                    dry,
                    picked_as: picked.clone(),
                    caller: c.caller(),
                    starts: Starts::Now,
                    quiet: true,
                    how: MuteHow::default(),
                });
            }
            lifted.push(if lasting { "ban" } else { "kick" });
        }
        if lifted.contains(&"mute") {
            // Every server, as !unmute's: one they left keeps its own copy (the audit of 7 December 2026, A6)
            for server in self.connected_servers() {
                self.send_marked(cx, server, vec![Line::new("unmute", &[&target.id], Some(&c.name))], None, false, Then::Nothing);
            }
        }
        self.log(Level::Info, c.server, "strike", format!("{} cleared {} strike(s) of {}{}", c.name, pardoned.len(), tag(&target.name, &target.id, &picked, "", true), if reason.is_empty() { String::new() } else { format!(": {reason}") }));
        c.reply(format!(
            "{who}: {} strike{} cleared{}.",
            pardoned.len(),
            if pardoned.len() == 1 { "" } else { "s" },
            if lifted.is_empty() { String::new() } else { format!(", and their {} lifted on every server", lifted.join(" and ")) }
        ));
    }

    // ---- the word lists (C5: small commands over the tables) -------------------------------------------------------

    fn rules_command(&mut self, c: &mut Caller, rest: &str) {
        let wanted = rest.trim();
        if c.member.is_some() {
            // From Discord there's room for all of it (the bot sends it over as many messages as it takes)
            c.reply(self.whole_list(wanted));
            return;
        }
        let rule = if wanted.is_empty() {
            None
        } else {
            self.rules.called(wanted).or_else(|| {
                let word = plain(wanted);
                self.rules.rules().iter().find(|r| r.words.iter().any(|w| plain(w.trim_matches('*')) == word))
            })
        };
        match rule {
            Some(rule) => c.reply(format!(
                "{}: {}. Words: {}{}",
                rule.name,
                rule.ladder().join("; "),
                rule.catches().join(", "),
                if rule.exceptions().is_empty() { String::new() } else { format!(" (not: {})", rule.exceptions().join(", ")) }
            )),
            None if !wanted.is_empty() => c.reply(format!("No list is called {wanted}, and none has that word.")),
            None => {
                if self.rules.rules().is_empty() {
                    c.reply("There are no word lists yet.");
                    return;
                }
                let lines: Vec<String> = self.rules.rules().iter().map(|r| format!("{} ({} words): {}", r.name, r.catches().len(), r.ladder().join("; "))).collect();
                c.reply(lines.join("\n"));
            }
        }
    }

    /// Every list in full, for Discord: its name, every word (an exception with its `-`), what each strike does, or
    /// that it only reports; the lists left out and why; that names are kept out by the words too. With `search`, the
    /// lists with it in their name or a word.
    fn whole_list(&self, search: &str) -> String {
        let wanted = plain(search);
        let lists: Vec<&WordRule> = self
            .rules
            .rules()
            .iter()
            .filter(|r| wanted.is_empty() || plain(&r.name).contains(&wanted) || r.words.iter().any(|w| plain(w).contains(&wanted)))
            .collect();
        if lists.is_empty() {
            if !wanted.is_empty() {
                return format!("No list is called {} or has it in a word.", search.trim());
            }
            if self.rules.left_out().is_empty() {
                return "There are no word lists yet.".to_owned();
            }
        }
        let words: usize = lists.iter().map(|r| r.catches().len()).sum();
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let with = if wanted.is_empty() { String::new() } else { format!(" with '{}'", search.trim()) };
        let mut out = vec![format!("{} list{}, {words} word{}{with}:", lists.len(), s(lists.len()), s(words))];
        for rule in &lists {
            let listed: Vec<String> = rule.catches().into_iter().chain(rule.exceptions().into_iter().map(|w| format!("-{w}"))).collect();
            out.push(String::new());
            out.push(format!("{}: {}", rule.name, if listed.is_empty() { "no words: only a strike climbs it".to_owned() } else { listed.join(", ") }));
            if rule.report_only || rule.steps.is_empty() {
                out.push("  Only reports: a ticket for the staff each time, nothing in game".to_owned());
            } else {
                out.extend(rule.ladder().iter().map(|step| format!("  {step}")));
            }
        }
        if wanted.is_empty() && !self.rules.left_out().is_empty() {
            out.push(String::new());
            out.push("Not in force until fixed:".to_owned());
            out.extend(self.rules.left_out().iter().map(|l| format!("  {l}")));
        }
        if wanted.is_empty() && self.settings.check_names {
            out.push(String::new());
            out.push(format!(
                "Names with one of these words in them are kicked as they join, or, for a list that only reports, the staff are asked about them. {}bannames shows the banned names.",
                self.settings.prefix
            ));
        }
        out.join("\n")
    }

    pub(super) fn save_rules(&mut self, cx: &Cx<'_>, c: &mut Caller, edited: Vec<WordRule>, removed: &[i64]) -> bool {
        let candidate: Vec<WordRule> = self
            .rules
            .rules()
            .iter()
            .filter(|r| !removed.contains(&r.id) && !edited.iter().any(|e| e.id == r.id))
            .cloned()
            .chain(edited.iter().cloned())
            .collect();
        match self.rules.edit(candidate) {
            Err(problems) => {
                c.reply(format!("Not changed: {}", problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")));
                false
            }
            Ok(_) => {
                for rule in &edited {
                    let result = cx.book.save_rule(rule);
                    self.db("a word rule", result);
                }
                for id in removed {
                    let result = cx.book.remove_rule(*id, cx.clock.wall);
                    self.db("a word rule", result);
                }
                self.reload(cx);
                true
            }
        }
    }

    fn banword(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        let text = rest.trim();
        if text.contains('|') {
            // The order decided 3 December 2026: mutes | shadow mutes | kicks | ban; the five parts of before still
            // read, with no shadow mutes
            let parts: Vec<&str> = text.split('|').map(str::trim).collect();
            let (mutes, shadows, kicks, ban, name) = match parts.as_slice() {
                [_, mutes, kicks, ban, name] => (*mutes, "", *kicks, *ban, *name),
                [_, mutes, shadows, kicks, ban, name] => (*mutes, *shadows, *kicks, *ban, *name),
                _ => {
                    c.reply(format!("Use: {p}banword <words> | <mutes> | <shadow mutes> | <kicks> | <ban> | <name>, e.g. {p}banword badword | 1d 7d | 1d | 1h 1d | 5 | slurs"));
                    return;
                }
            };
            let words: Vec<String> = parts[0].split([',', ' ']).map(str::trim).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
            let name = name.to_lowercase();
            let steps = match crate::ladder_text::steps_of(mutes, shadows, kicks, ban) {
                Ok(steps) => steps,
                Err(why) => {
                    c.reply(format!("Not added: {why}."));
                    return;
                }
            };
            if let Some(existing) = self.rules.called(&name).cloned() {
                let same = match &steps {
                    None => existing.report_only,
                    Some(steps) => !existing.report_only && existing.steps == *steps,
                };
                if !same && !(mutes.is_empty() && shadows.is_empty() && kicks.is_empty() && ban.is_empty()) {
                    c.reply(format!("The {} list does something else ({}): {p}changebanword changes that; leave the parts blank to add words to it.", existing.name, existing.ladder().join("; ")));
                    return;
                }
                return self.add_words(cx, c, existing, &words);
            }
            let (id, position) = self.db("a word rule", cx.book.next_rule());
            let mut rule = WordRule::new(id, &name).with_words(words.iter());
            rule.position = position;
            rule = match steps {
                None => rule.reporting(),
                Some(steps) => rule.with_steps(steps),
            };
            let ladder = rule.ladder().join("; ");
            if self.save_rules(cx, c, vec![rule], &[]) {
                self.log(Level::Info, c.server, "rule", format!("{} made the word list {name}: {ladder}", c.name));
                c.reply(format!("The {name} list is made, with {} word{}: {ladder}. Names with them are kicked too.", words.len(), if words.len() == 1 { "" } else { "s" }));
            }
            return;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let lists = self.rules.rules().iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", ");
        let Some((list, words)) = words.split_last().filter(|(_, w)| !w.is_empty()) else {
            c.reply(format!("Use: {p}banword <words> <list> adds them to a list (the lists: {lists}); {p}banword <words> | <mutes> | <shadow mutes> | <kicks> | <ban> | <name> makes a new one."));
            return;
        };
        let Some(rule) = self.rules.called(list).cloned() else {
            c.reply(format!("There's no list called {list} (the lists: {lists}). To make it: {p}banword {} | <mutes> | <shadow mutes> | <kicks> | <ban> | {list}", words.join(" ")));
            return;
        };
        let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        self.add_words(cx, c, rule, &words);
    }

    fn add_words(&mut self, cx: &Cx<'_>, c: &mut Caller, mut rule: WordRule, words: &[String]) {
        let mut added = Vec::new();
        let mut had = Vec::new();
        for word in words {
            let caught = self.chat.find(word.trim_matches('*')).iter().any(|hit| hit.rule == rule.id) || rule.words.contains(word);
            if caught {
                had.push(word.clone());
            } else {
                rule.words.push(word.clone());
                added.push(word.clone());
            }
        }
        if added.is_empty() {
            c.reply(format!("The {} list catches {} already.", rule.name, had.join(", ")));
            return;
        }
        let name = rule.name.clone();
        if self.save_rules(cx, c, vec![rule], &[]) {
            self.log(Level::Info, c.server, "rule", format!("{} added {} to the word list {name}", c.name, added.join(", ")));
            c.reply(format!("Added to the {name} list: {}.{}", added.join(", "), if had.is_empty() { String::new() } else { format!(" It caught {} already.", had.join(", ")) }));
        }
    }

    fn unbanword(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let (words, list) = match rest.split_once('|') {
            Some((words, list)) => (words.trim(), Some(list.trim())),
            None => (rest.trim(), None),
        };
        if words.is_empty() {
            // `| <list>`: the whole list
            let Some(rule) = list.and_then(|l| self.rules.called(l)).cloned() else {
                c.reply(format!("Use: {}unbanword <words> [| list], or | <list> for the whole list.", self.settings.prefix));
                return;
            };
            if self.save_rules(cx, c, Vec::new(), &[rule.id]) {
                self.log(Level::Info, c.server, "rule", format!("{} took the word list {} off", c.name, rule.name));
                c.reply(format!("The {} list is gone (its strikes stay on the record).", rule.name));
            }
            return;
        }
        let wanted: Vec<String> = words.split([',', ' ']).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        let mut edited = Vec::new();
        let mut removed = Vec::new();
        let mut taken = Vec::new();
        for rule in self.rules.rules() {
            if list.is_some_and(|l| self.rules.called(l).is_none_or(|r| r.id != rule.id)) {
                continue;
            }
            let mut rule = rule.clone();
            let before = rule.words.len();
            rule.words.retain(|w| !wanted.iter().any(|x| plain(x) == plain(w) || plain(x) == plain(w.trim_start_matches('-'))));
            if rule.words.len() != before {
                taken.push(rule.name.clone());
                if rule.catches().is_empty() {
                    // A list left with no words goes too: every one this takes the last word from (the audit of 7
                    // December 2026, A14: only the first went, the rest left as ladders that catch nothing)
                    removed.push(rule.id);
                } else {
                    edited.push(rule);
                }
            }
        }
        if taken.is_empty() {
            c.reply(format!("No list has {}.", wanted.join(", ")));
            return;
        }
        if self.save_rules(cx, c, edited, &removed) {
            self.log(Level::Info, c.server, "rule", format!("{} took {} off the word list ({})", c.name, wanted.join(", "), taken.join(", ")));
            c.reply(format!("Taken off: {} ({}).", wanted.join(", "), taken.join(", ")));
        }
    }

    fn changebanword(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        let p = self.settings.prefix.clone();
        // mutes | shadow mutes | kicks | ban, or the four parts of before (no shadow mutes)
        let (mutes, shadows, kicks, ban) = match parts.as_slice() {
            [_, mutes, kicks, ban] => (*mutes, "", *kicks, *ban),
            [_, mutes, shadows, kicks, ban] => (*mutes, *shadows, *kicks, *ban),
            _ => {
                c.reply(format!("Use: {p}changebanword <list | word> | <mutes> | <shadow mutes> | <kicks> | <ban>"));
                return;
            }
        };
        let word = plain(parts[0]);
        let Some(rule) = self.rules.called(parts[0]).or_else(|| self.rules.rules().iter().find(|r| r.words.iter().any(|w| plain(w) == word))).cloned() else {
            c.reply(format!("No list is called {}, and none has that word.", parts[0]));
            return;
        };
        let steps = match crate::ladder_text::steps_of(mutes, shadows, kicks, ban) {
            Ok(steps) => steps,
            Err(why) => {
                c.reply(format!("Not changed: {why}."));
                return;
            }
        };
        let mut edited = rule.clone();
        match steps {
            None => edited = edited.reporting(),
            Some(steps) => {
                edited.report_only = false;
                edited.steps = steps;
            }
        }
        let ladder = edited.ladder().join("; ");
        if self.save_rules(cx, c, vec![edited], &[]) {
            self.log(Level::Info, c.server, "rule", format!("{} changed the word list {}: {ladder}", c.name, rule.name));
            c.reply(format!("The {} list now: {ladder}.", rule.name));
        }
    }

    fn banname(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let text = rest.trim();
        if text.is_empty() {
            c.reply(format!("Use: {}banname <player | name>", self.settings.prefix));
            return;
        }
        // A bare number names nobody's name (`!banname 9` is refused): a #number is a player
        if text.bytes().all(|b| b.is_ascii_digit()) {
            c.reply(format!("{text} isn't a name to ban: use the player's #{text}, or their name."));
            return;
        }
        let on = self.roster();
        let found = if text.starts_with('#') || text.starts_with('@') || is_player_id(text) || on.iter().any(|p| plain(&p.name) == plain(text)) {
            match self.target(cx, c, text, Scope::Seen, false, &|_| false) {
                Some((target, _, _)) => Some(target),
                None => return,
            }
        } else {
            None
        };
        if let Some(target) = &found
            && let Some(why) = self.outranks(cx, c, target)
        {
            c.reply(why);
            return;
        }
        let name = found.as_ref().map_or_else(|| text.to_owned(), |t| t.name.clone());
        self.ban_a_name(cx, c, &name, "", found.as_ref());
    }

    /// A name banned: whoever uses it is kicked as they join, until they change it (no strike). Whoever's on with it
    /// now is kicked now.
    pub(super) fn ban_a_name(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, note: &str, target: Option<&Candidate>) {
        let folded = plain_name(name);
        if folded.is_empty() || name.trim().is_empty() {
            c.reply("That name has nothing in it to ban.");
            return;
        }
        let added = self.db("a banned name", cx.book.ban_name(name.trim(), &folded, &c.name, note, cx.clock.wall));
        self.reload(cx);
        if !added {
            c.reply(format!("The name {} is banned already.", name.trim()));
        } else {
            self.log(Level::Info, c.server, "name", format!("{} banned the name {}", c.name, name.trim()));
            c.reply(format!("The name {} is banned: whoever uses it is kicked as they join, until they change it.", name.trim()));
        }
        // Whoever's on with it now: never someone of the caller's rank or above, nor an exempt rank, whom a join never
        // name-kicks either (the audit of 7 December 2026, A3: an admin's `!banname Fran` kicked faculty "Fran Smith")
        let on: Vec<(i64, super::Player)> = self.servers.values().filter(|s| s.connected).flat_map(|s| s.players.values().map(move |p| (s.id, p.clone()))).collect();
        let actor = c.actor();
        let mut spared = Vec::new();
        for (server, player) in on {
            if target.is_some_and(|t| t.id == player.id) || matches!(self.names.judge(&player.name), crate::names::NameVerdict::Banned(_)) {
                let rank = self.rank(cx, &player.id);
                if !crate::rank::may_act_on(c.rank, rank) || self.settings.exempt.contains(&rank) {
                    spared.push(tag(&player.name, &player.id, "", &self.server_name(server), false));
                    continue;
                }
                let hit = crate::matcher::Hit { rule: 0, word: name.to_owned(), found: folded.clone(), start: 0, end: 0 };
                self.kick_name(cx, server, &player, &hit, true, Some(&actor));
            }
        }
        if !spared.is_empty() {
            c.reply(format!("Left on, for their rank: {}.", spared.join(", ")));
        }
    }

    fn unbanname(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let text = rest.trim();
        let banned = self.db("the banned names", cx.book.banned_names());
        let entry = if let Some(number) = text.strip_prefix('@').and_then(|n| n.parse::<usize>().ok()) {
            let picks = self.picks_of(cx, c);
            picks.get(number.wrapping_sub(1)).and_then(|pick| banned.iter().find(|(_, n, _, _)| *n == pick.name)).cloned()
        } else {
            banned.iter().find(|(_, n, _, _)| plain_name(n) == plain_name(text)).cloned()
        };
        let Some((id, name, _, _)) = entry else {
            c.reply(format!("No banned name is {text}: {}bannames lists them.", self.settings.prefix));
            return;
        };
        self.db("a banned name", cx.book.unban_name(id));
        self.reload(cx);
        self.log(Level::Info, c.server, "name", format!("{} took the name {name} off the banned names", c.name));
        c.reply(format!("The name {name} isn't banned any more{}.", if self.names.judge(&name) == crate::names::NameVerdict::Fine { String::new() } else { " (a word list still keeps it out)".to_owned() }));
    }

    fn bannames(&mut self, c: &mut Caller, rest: &str) {
        let filter = plain(rest);
        let names: Vec<String> = self.banned.iter().rev().map(|(_, n)| n.clone()).filter(|n| filter.is_empty() || plain(n).contains(&filter)).collect();
        if names.is_empty() {
            c.reply("No names are banned.");
            return;
        }
        // From Discord, every one: there's room (the bot sends it over as many messages as it takes)
        let whole = c.member.is_some();
        let entries: Vec<Candidate> = names.iter().take(if whole { usize::MAX } else { LISTED }).map(|n| Candidate { id: String::new(), name: n.clone(), on: None, last_seen: None }).collect();
        let picks_key = c.picks_key();
        let mut have = self.picks.get(&picks_key).map(|(_, e)| e.clone()).unwrap_or_default();
        let mut lines = Vec::new();
        for entry in entries {
            let number = match have.iter().position(|e| e.id.is_empty() && e.name == entry.name) {
                Some(at) => at + 1,
                None => {
                    have.push(entry.clone());
                    have.len()
                }
            };
            lines.push(format!("{} (@{number})", entry.name));
        }
        self.picks.insert(picks_key, (self.clock_mono, have));
        if whole {
            lines.insert(0, format!("{} banned name{}, the latest first:", names.len(), if names.len() == 1 { "" } else { "s" }));
            lines.push(String::new());
        }
        c.reply(format!("{}\n{}unbanname @number takes one off.", lines.join("\n"), self.settings.prefix));
    }

    // ---- votes -----------------------------------------------------------------------------------------------------

    fn novote(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((target, picked, words)) = self.target(cx, c, rest, Scope::Seen, false, &timeish) else { return };
        if let Some(why) = self.outranks(cx, c, &target) {
            c.reply(why);
            return;
        }
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let (given, reason) = match time_first(&words) {
            Ok((given, rest)) => (given, joined(&rest.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>())),
            Err(why) => {
                c.reply(why.to_string());
                return;
            }
        };
        let now = cx.clock.wall;
        let until = match given {
            Given::For(t) => Some(now + t as i64),
            _ => None,
        };
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, now));
        // Changing someone's !novote is anyone's who may use it, whoever gave it, as lifting is (D26)
        let result = cx.book.no_vote(key, &c.name, c.rank, &reason, c.server, now, until);
        self.db("a !novote", result);
        let who = self.shown(&target, &picked, c.server);
        let how_long = match given {
            Given::For(t) => format!("for {}", describe_time(t)),
            _ => "until a moderator gives them back".to_owned(),
        };
        let public = format!("{} took {}'s votes away {how_long}{}.", c.name, self.public_tag(&target.id, &target.name), if reason.is_empty() { String::new() } else { format!(": {reason}") });
        if let Some((server, _, _)) = target.on.clone() {
            self.say(server, &lore::callout("no votes", &public).unwrap_or(public.clone()));
        }
        self.log(Level::Info, c.server, "vote", format!("{} took {}'s votes away {how_long}", c.name, tag(&target.name, &target.id, "", "", true)));
        c.reply(format!("{who} can't call votes {how_long} on every server: any vote they call is cancelled at once (they can still vote on others')."));
    }

    fn allowvote(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((target, picked, _)) = self.target(cx, c, rest, Scope::Seen, true, &|_| false) else { return };
        let now = cx.clock.wall;
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, now));
        let rows = self.db("the votes taken away", cx.book.no_votes(now));
        if !rows.iter().any(|r| r.player == key) {
            c.reply(format!("{} can call votes already.", self.shown(&target, &picked, c.server)));
            return;
        }
        // Giving them back is anyone's who may use !allowvote, whoever took them (D26); never their own
        if self.is_self(cx, c, &target.id) {
            c.reply("Not given back: you can't give your own votes back.".to_owned());
            return;
        }
        self.db("a !novote", cx.book.allow_votes(key, &c.name, now));
        let line = format!("{} gave your votes back: you can call votes again.", c.name);
        for (server, _) in self.on(&target.id) {
            self.tell(server, &target.id, &lore::callout("votes back", &line).unwrap_or(line.clone()));
        }
        c.reply(format!("{} can call votes again.", self.shown(&target, &picked, c.server)));
    }

    fn novotes(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let now = cx.clock.wall;
        let rows = self.db("the votes taken away", cx.book.no_votes(now));
        if rows.is_empty() {
            c.reply(format!("Everyone can call votes: nobody's votes are away ({}novote <player> [time]).", self.settings.prefix));
            return;
        }
        let mut entries = Vec::new();
        let mut labels = Vec::new();
        for row in rows.iter().take(LISTED) {
            let Some(p) = self.db("a player", cx.book.player_at(row.player)) else { continue };
            entries.push(self.candidate(&p.id, &p.name, p.last_seen));
            let left = row.until.map_or_else(|| "for good".to_owned(), |u| format!("{} more", ago(u - now)));
            labels.push(format!("{left}, by {}{}", row.by_name, if row.reason.is_empty() { String::new() } else { format!(": {}", row.reason) }));
        }
        let numbers = self.offer(cx, c, &entries);
        let mut lines: Vec<String> = entries.iter().zip(numbers).zip(labels).map(|((e, n), l)| format!("{}: {l}", self.describe(c, e, &format!("@{n}")))).collect();
        lines.push(format!("{}allowvote @number gives one their votes back.", self.settings.prefix));
        c.reply(lines.join("\n"));
    }

    // ---- ranks -----------------------------------------------------------------------------------------------------

    fn promote(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let Some((target, picked, _)) = self.target(cx, c, rest, Scope::Seen, false, &|_| false) else { return };
        let who = self.shown(&target, &picked, c.server);
        if self.is_self(cx, c, &target.id) {
            c.reply("Not your own rank.");
            return;
        }
        let now_rank = self.rank(cx, &target.id);
        let new = if name == "promote" {
            let Some(up) = now_rank.up() else {
                c.reply(format!("{who} is the host: there's nothing above."));
                return;
            };
            // Up to the rank below the caller's own: moderators make probationary moderators, admins make moderators,
            // faculty (and the host) make admins. Faculty and the host are never given in a game (D24)
            let most = c.rank.down().unwrap_or(Rank::Player).min(Rank::Admin);
            if up > most {
                if up >= Rank::Faculty && c.rank >= Rank::Faculty {
                    c.reply(format!("{who} is {}: {MADE_ONLY_BY_THE_HOST}", now_rank.a()));
                } else {
                    c.reply(format!("You can promote up to {} at most; {who} is {} now.", most.a(), now_rank.a()));
                }
                return;
            }
            up
        } else {
            if now_rank == Rank::Player {
                c.reply(format!("{who} has no rank to lose."));
                return;
            }
            if now_rank >= Rank::Faculty {
                c.reply(format!("{who} is {}: {MADE_ONLY_BY_THE_HOST}", now_rank.a()));
                return;
            }
            if now_rank >= c.rank {
                c.reply(format!("{who} is {}; you can't demote them.", now_rank.a()));
                return;
            }
            now_rank.down().unwrap_or(Rank::Player)
        };
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
        self.set_rank(cx, key, &target.id, now_rank, new, &c.name, None);
        self.log(Level::Info, c.server, "rank", format!("{} {name}d {}: {} -> {}", c.name, tag(&target.name, &target.id, "", "", true), now_rank.word(), new.word()));
        if new > now_rank {
            let line = format!("{} made you {} here.", c.name, new.a());
            for (server, _) in self.on(&target.id) {
                self.tell(server, &target.id, &lore::callout("promoted", &line).unwrap_or(line.clone()));
            }
        }
        c.reply(if new == Rank::Player { format!("{who} has no rank now (was {}).", now_rank.a()) } else { format!("{who} is {} now (was {}).", new.a(), now_rank.a()) });
    }

    fn admin(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let words: Vec<&str> = rest.split_whitespace().collect();
        match words.first().map(|w| w.to_lowercase()).as_deref() {
            None | Some("list") => {
                let admins: Vec<String> = self.db("the ranks", cx.book.ranked()).into_iter().filter(|r| r.3 == Rank::Admin).map(|r| tag(&r.2, &r.1, "", "", false)).collect();
                c.reply(if admins.is_empty() { "No admins.".to_owned() } else { format!("Admins ({}): {}", admins.len(), admins.join(", ")) });
            }
            Some(verb @ ("add" | "remove")) => {
                let text = rest.trim()[verb.len()..].trim().to_owned();
                let Some((target, picked, _)) = self.target(cx, c, &text, Scope::Seen, false, &|_| false) else { return };
                let who = self.shown(&target, &picked, c.server);
                // Weighed as !promote and !demote weigh it (the audit of 4 December 2026; it matters once the host
                // gives !admin to a rank below faculty): never one's own rank, and making or unmaking an admin takes a
                // rank above an admin's
                if self.is_self(cx, c, &target.id) {
                    c.reply("Not your own rank.");
                    return;
                }
                let old = self.rank(cx, &target.id);
                let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
                if verb == "add" {
                    if old >= Rank::Admin {
                        c.reply(if old > Rank::Admin { format!("{who} is {}, above an admin.", old.a()) } else { format!("{who} is an admin already.") });
                        return;
                    }
                    if c.rank <= Rank::Admin {
                        let most = c.rank.down().unwrap_or(Rank::Player);
                        c.reply(format!("You can make up to {} at most: an admin is made by a rank above.", most.a()));
                        return;
                    }
                    self.set_rank(cx, key, &target.id, old, Rank::Admin, &c.name, None);
                    c.reply(format!("{who} is an admin now, on every server (was {}).", old.a()));
                } else {
                    if old != Rank::Admin {
                        c.reply(format!("{who} isn't an admin."));
                        return;
                    }
                    if c.rank <= Rank::Admin {
                        c.reply(format!("{who} is an admin; you can't remove them."));
                        return;
                    }
                    self.set_rank(cx, key, &target.id, old, Rank::Moderator, &c.name, None);
                    c.reply(format!("{who} is a moderator now, on every server (was an admin)."));
                }
            }
            Some(_) => c.reply(format!("Use: {}admin [list | add <player> | remove <player>]", self.settings.prefix)),
        }
    }

    fn roles(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let ranked = self.db("the ranks", cx.book.ranked());
        let mut lines = Vec::new();
        for rank in [Rank::Host, Rank::Faculty, Rank::Admin, Rank::Moderator, Rank::Probationary, Rank::Member] {
            let names: Vec<String> = ranked.iter().filter(|r| r.3 == rank).map(|r| tag(&r.2, &r.1, "", "", false)).collect();
            lines.push(format!("{} ({}): {}", rank.plural(), names.len(), if names.is_empty() { "none".to_owned() } else { names.join(", ") }));
        }
        c.reply(lines.join("\n"));
    }

    // ---- probationary moderators' requests -------------------------------------------------------------------------

    /// A probationary moderator's acting command, as a request a moderator or admin confirms.
    pub(super) fn request_of(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let follows: Box<dyn Fn(&str) -> bool> = match name {
            "strike" => {
                let rules: Vec<String> = self.rules.rules().iter().map(|r| r.name.clone()).collect();
                Box::new(move |w: &str| w == "name" || rules.iter().any(|r| plain(r) == plain(w)))
            }
            _ => Box::new(timeish),
        };
        let Some((target, _, words)) = self.target(cx, c, rest, Scope::Seen, false, follows.as_ref()) else { return };
        if let Some(why) = self.outranks(cx, c, &target) {
            c.reply(why);
            return;
        }
        let mut needs = Rank::Moderator;
        if name == "strike" && words.first().is_some_and(|w| w.eq_ignore_ascii_case("name")) {
            // A name banned by strike is for !banname's rank to confirm (decided 22 December 2026), as far
            // as a request goes: an admin
            let p = self.settings.prefix.clone();
            match self.needs(cx, "banname", banname_rank()) {
                Needs::Off => {
                    c.reply(format!("A strike on a name bans it: {p}banname is switched off here."));
                    return;
                }
                Needs::Rank(needed) if needed > Rank::Admin => {
                    c.reply(format!("A strike on a name bans it: {p}banname is for {} and up.", needed.plural()));
                    return;
                }
                Needs::Rank(needed) => needs = needed.max(Rank::Moderator),
            }
        } else if name == "strike"
            && let Some(rule) = words.first().and_then(|w| self.rules.called(w)).cloned()
            && !rule.report_only
        {
            // A strike whose next step bans is for !ban's rank to confirm from the start, as a moderator's own strike
            // is: a moderator's confirm made it a second request, for an admin, and left this one waiting to be
            // confirmed again (the audit of 7 December 2026, A9: two strikes, two bans for one)
            let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
            let rows = self.strike_rows(cx, key);
            let previous = live_strikes(&rows, rule.id, cx.clock.wall, self.settings.forget, self.settings.all_dry);
            if let Next::Strike { does: crate::rules::Does::Ban, .. } = rule.next(previous) {
                let p = self.settings.prefix.clone();
                match self.needs(cx, "ban", Rank::Admin) {
                    Needs::Off => {
                        c.reply(format!("A strike on {} now bans for good, and {p}ban is switched off here: nothing was done.", rule.name));
                        return;
                    }
                    Needs::Rank(needed) if needed > Rank::Admin => {
                        c.reply(format!("A strike on {} now bans for good: {p}ban is for {} and up.", rule.name, needed.plural()));
                        return;
                    }
                    Needs::Rank(needed) => needs = needed.max(Rank::Moderator),
                }
            }
        }
        self.make_request(cx, c, name, &target, &words, needs);
    }

    fn make_request(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, target: &Candidate, words: &[String], needs: Rank) {
        let now = cx.clock.wall;
        let waiting = self.db("the requests", cx.book.waiting_requests());
        if waiting.iter().filter(|r| r.by_player == c.key && c.key.is_some()).count() >= MOST_REQUESTS {
            c.reply(format!("You have {MOST_REQUESTS} requests waiting already: a moderator decides those first."));
            return;
        }
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, now));
        let kind = matches!(name, "mute" | "shadowmute").then_some(c.kind).filter(|k| *k != MuteKind::All);
        let slot = self.db("a request", cx.book.add_request(now, c.server, c.key, &c.name, name, Some(key), &target.name, words, Some(needs), kind));
        let p = self.settings.prefix.clone();
        let what = format!("{p}{name} {} {}{}", target.name, words.join(" "), only_kind(kind)).trim().to_owned();
        let line = format!("{} ({}) asks: {what}. {p}confirm {slot} or {p}deny {slot} [why].", c.name, c.rank.said());
        let line = lore::callout("request", &line).unwrap_or(line);
        for server in self.connected_servers() {
            let staff: Vec<String> = self.servers.get(&server).map(|s| s.players.values().map(|p| p.id.clone()).collect()).unwrap_or_default();
            for id in staff {
                if id != c.id && self.rank(cx, &id) >= needs {
                    self.tell(server, &id, &line);
                }
            }
        }
        self.log(Level::Info, c.server, "request", format!("{} asked for {what} (request {slot})", c.name));
        c.reply(format!("Request {slot}: {what}. It waits for {} to confirm it.", if needs == Rank::Admin { "an admin" } else { "a moderator or admin" }));
    }

    /// A probationary moderator no longer one (demoted, their rank gone with a ban, a role taken off on a server):
    /// their requests waiting are dropped ([`Vergil::set_rank`]).
    pub(super) fn drop_requests(&mut self, cx: &Cx<'_>, key: i64, by: &str) {
        for row in self.db("the requests", cx.book.waiting_requests()).into_iter().filter(|r| r.by_player == Some(key)) {
            let result = cx.book.decide_request(row.id, "dropped", by, "no longer a probationary moderator", "", None, cx.clock.wall);
            self.db("a request", result);
        }
    }

    fn requests(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let waiting = self.db("the requests", cx.book.waiting_requests());
        if waiting.is_empty() {
            c.reply("No requests are waiting.");
            return;
        }
        let now = cx.clock.wall;
        let p = self.settings.prefix.clone();
        let lines: Vec<String> = waiting
            .iter()
            .map(|r| {
                let admin = if r.needs == Some(Rank::Admin) { " (for an admin: it bans them for good)" } else { "" };
                format!("{}: {} asked {} ago: {p}{} {} {}{}", r.slot, r.by_name, ago(now - r.time), r.command, r.target_name, r.words.join(" "), only_kind(Some(r.kind).filter(|k| *k != MuteKind::All))).trim_end().to_owned() + admin
            })
            .collect();
        c.reply(format!("{}\n{p}confirm <number> or {p}deny <number> [why].", lines.join("\n")));
    }

    fn picked_request(&mut self, cx: &Cx<'_>, c: &mut Caller, text: &str) -> Option<(crate::book::RequestRow, Vec<String>)> {
        let mut words = text.split_whitespace();
        let first = words.next().unwrap_or("");
        let Ok(slot) = first.trim_start_matches('#').parse::<i64>() else {
            c.reply(format!("'{first}' isn't a request's number: {}requests lists them.", self.settings.prefix));
            return None;
        };
        let waiting = self.db("the requests", cx.book.waiting_requests());
        let Some(row) = waiting.into_iter().find(|r| r.slot == slot) else {
            c.reply(format!("No request {slot} is waiting."));
            return None;
        };
        Some((row, words.map(str::to_owned).collect()))
    }

    fn confirm(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((row, instead)) = self.picked_request(cx, c, rest) else { return };
        if row.needs == Some(Rank::Admin) && c.rank < Rank::Admin {
            c.reply(format!("Request {} would ban: it's for an admin to confirm.", row.slot));
            return;
        }
        if row.by_player == c.key && c.key.is_some() {
            c.reply("Not your own request.");
            return;
        }
        let target = row.target.and_then(|key| self.db("a player", cx.book.player_at(key)));
        let Some(target) = target else {
            c.reply(format!("Request {}'s player isn't known any more.", row.slot));
            return;
        };
        let (command, words) = if instead.is_empty() {
            (row.command.clone(), row.words.clone())
        } else {
            (instead[0].trim_start_matches(self.settings.prefix.as_str()).to_lowercase(), instead[1..].to_vec())
        };
        // What runs is the confirmer's own command, the one asked for or theirs instead (another command, done to the
        // same player: `!confirm 3 strike slurs`), so it passes every check it would typed by them: its rank as the
        // host set it, switched off, where it may be typed (`!restartserver off` is `!cancelrestart` here too). Until
        // the audit of 4 December 2026 it ran unchecked: a moderator's `!confirm 3 ban perm` banned for good
        let p = self.settings.prefix.clone();
        let joined_words = words.join(" ");
        let (command, words) = match crate::command::same_as(&command, &joined_words) {
            (same, after) if same != command => (same.to_owned(), after.split_whitespace().map(str::to_owned).collect()),
            _ => (command, words),
        };
        let Some(spec) = find_spec(&command) else {
            c.reply(format!("There's no {p}{command}. Request {} is still waiting: nothing was done.", row.slot));
            return;
        };
        let in_game = c.server.is_some() && !c.id.is_empty();
        match self.may_run(cx, c.rank, spec, in_game) {
            Ok(false) => {}
            Ok(true) => {
                // A probationary moderator (where the host let them confirm) would only be asking in turn
                c.reply(format!("On probation, {p}{command} is a request of your own: a moderator or admin confirms request {}.", row.slot));
                return;
            }
            Err(why) => {
                c.reply(format!("{why} Request {} is still waiting: nothing was done.", row.slot));
                return;
            }
        }
        // Done now, as the confirmer's; the record keeps both names
        let text = format!("{} {}", target.id, words.join(" "));
        // A mute's kind as the request's form picked it (a ticket card's Mute, Discord's /mute); the confirmer's own
        // command instead is as they typed it
        let kind = if instead.is_empty() { row.kind } else { MuteKind::All };
        let mut inner = Caller { server: c.server, id: c.id.clone(), name: c.name.clone(), number: c.number, rank: c.rank, key: c.key, source: c.source, member: c.member.clone(), kind, out: Vec::new() };
        let marks = self.db("the ledger", cx.book.marks());
        self.run(cx, &mut inner, &command, text.trim());
        let outcome = inner.out.join(" ");
        c.out.extend(inner.out);
        // It's confirmed once it's left its mark: a ledger entry, a strike (other commands count as done). One that
        // didn't, or whose console turns it down, leaves the request waiting, never marked confirmed. An event rule's
        // act meanwhile is no mark of it (`Book::marked_since` leaves rules' out)
        let (actions, strikes) = self.db("the ledger", cx.book.marked_since(target.key, marks));
        let acted = match command.as_str() {
            "strike" => strikes > 0,
            "kick" | "mute" | "shadowmute" | "unmute" | "warn" | "pardon" | "ban" | "unban" => !actions.is_empty(),
            _ => true,
        };
        if !acted {
            c.reply(format!("Request {} is still waiting: nothing was done.", row.slot));
            return;
        }
        // What ran, as the command typed: the one asked for, or what the confirmer gave instead
        let asked = format!("{p}{} {} {}", row.command, row.target_name, row.words.join(" ")).trim().to_owned();
        let ran = format!("{p}{command} {} {}", row.target_name, words.join(" ")).trim().to_owned();
        let instead = if ran == asked { String::new() } else { format!(" ({ran} instead)") };
        let told = format!("{} confirmed your request {}, {p}{} {}{instead}: {outcome}", c.name, row.slot, row.command, row.target_name);
        let told = lore::callout("request confirmed", &told).unwrap_or(told);
        let confirming = super::Confirming { row, by: c.name.clone(), server: c.server, told, ran, command };
        // An action the console has yet to answer: decided once it has
        let waiting_on = actions.iter().rev().find(|a| self.pending.values().any(|p| matches!(p.then, super::Then::Action { action, .. } if action == **a))).copied();
        match waiting_on {
            Some(action) => {
                self.confirming.insert(action, confirming);
            }
            None => self.request_confirmed(cx, confirming),
        }
    }

    /// A request confirmed, now that what it ran has gone through: decided, the one who asked told, logged.
    pub(super) fn request_confirmed(&mut self, cx: &Cx<'_>, confirming: super::Confirming) {
        let super::Confirming { row, by, server, told, ran, command } = confirming;
        let result = cx.book.decide_request(row.id, "confirmed", &by, "", &told, Some(&ran), cx.clock.wall);
        self.db("a request", result);
        self.tell_requester(cx, &row, &told);
        let p = self.settings.prefix.clone();
        self.log(Level::Info, server, "request", format!("{by} confirmed request {} by {}: {p}{command} {}", row.slot, row.by_name, row.target_name));
    }

    fn deny(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some((row, why)) = self.picked_request(cx, c, rest) else { return };
        let why = why.join(" ");
        let p = self.settings.prefix.clone();
        let told = format!("{} turned down your request {}, {p}{} {}{}", c.name, row.slot, row.command, row.target_name, if why.is_empty() { ".".to_owned() } else { format!(": {why}") });
        let told = lore::callout("request denied", &told).unwrap_or(told);
        let result = cx.book.decide_request(row.id, "denied", &c.name, &why, &told, None, cx.clock.wall);
        self.db("a request", result);
        self.tell_requester(cx, &row, &told);
        self.log(Level::Info, c.server, "request", format!("{} turned down request {} by {}", c.name, row.slot, row.by_name));
        c.reply(format!("Request {} turned down; {} is told.", row.slot, row.by_name));
    }

    /// The one who asked hears how it went: now, if they're on; else as they next join.
    fn tell_requester(&mut self, cx: &Cx<'_>, row: &crate::book::RequestRow, told: &str) {
        let Some(key) = row.by_player else { return };
        let Some(p) = self.db("a player", cx.book.player_at(key)) else { return };
        let on = self.on(&p.id);
        if let Some((server, _)) = on.first() {
            self.tell(*server, &p.id, told);
            let result = cx.book.told_outcome(row.id);
            self.db("a request", result);
        }
    }

    // ---- the server ------------------------------------------------------------------------------------------------

    fn restartserver(&mut self, c: &mut Caller, rest: &str) {
        let Some(server) = c.server else {
            c.reply("Name the server: `huragok server restart <name>` from outside a game.");
            return;
        };
        let words: Vec<&str> = rest.split_whitespace().collect();
        let (after_game, countdown, reason) = match words.first() {
            Some(w) if w.eq_ignore_ascii_case("gameover") => (true, None, words[1..].join(" ")),
            Some(w) if is_time(w) => match crate::time::parse_time(w) {
                Ok(t) if t <= 3_600 => (false, Some(t), words[1..].join(" ")),
                Ok(_) => {
                    c.reply("A restart's countdown is an hour at most.");
                    return;
                }
                Err(why) => {
                    c.reply(why.to_string());
                    return;
                }
            },
            _ => (false, None, words.join(" ")),
        };
        let reason = if reason.is_empty() { format!("{} restarted the server", c.name) } else { reason };
        self.out.push(super::Effect::Restart(super::RestartAsk {
            server,
            after_game,
            when_empty: false,
            countdown,
            reason: reason.clone(),
            by: c.name.clone(),
            caller: c.caller(),
        }));
        c.reply(if after_game {
            "This server restarts once this game ends.".to_owned()
        } else {
            format!("This server restarts{}.", countdown.map(|t| format!(" in {}", describe_time(t))).unwrap_or_else(|| " after the usual countdown".to_owned()))
        });
    }

    fn respawn(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let Some(server) = c.server else {
            c.reply("!respawn is for someone in a game.");
            return;
        };
        let words: Vec<&str> = rest.split_whitespace().collect();
        let others = c.rank >= Rank::Admin && !words.is_empty();
        let (id, name) = if others {
            // Never the start of a name (the audit of 7 December 2026, A11)
            let Some((target, _, _)) = self.target(cx, c, rest, Scope::Here, false, &|_| true) else { return };
            if let Some(why) = self.outranks(cx, c, &target) {
                c.reply(why);
                return;
            }
            (target.id, target.name)
        } else {
            if c.rank < Rank::Admin && self.respawned.get(&c.id).is_some_and(|at| cx.clock.mono.duration_since(*at) < RESPAWN_EVERY) {
                c.reply("You can respawn yourself once a minute.");
                return;
            }
            (c.id.clone(), c.name.clone())
        };
        let Some(view) = self.servers.get(&server) else { return };
        if view.phase.as_deref().is_some_and(|p| p != "playing" && p != "in_game" && p != "game") {
            c.reply("There's no round under way to respawn in.");
            return;
        }
        let Some(player) = view.players.values().find(|p| p.id == id).cloned() else {
            c.reply(format!("{name} isn't on this server."));
            return;
        };
        let Some(team) = player.team.clone().filter(|t| !t.is_empty()) else {
            c.reply("Respawning moves a player to another team and back: this game has no teams.");
            return;
        };
        let other = if team.eq_ignore_ascii_case("red") { "blue" } else { "red" };
        // The console has no kill: a team move respawns them at once, and the move back puts them on their team
        // (never tried with players: kept for when Project Reclaimer gives a better way, C7)
        let lines = vec![Line::new("team", &[&id, other], Some(&c.name)), Line::new("team", &[&id, &team.to_lowercase()], Some(&c.name))];
        self.send(server, lines, Some(&format!("respawn {id}")), true, Then::Nothing);
        self.respawned.insert(c.id.clone(), cx.clock.mono);
        let line = format!("{name} respawned on {team} team{}.", if others && words.len() > 1 { format!(": {}", words[1..].join(" ")) } else { String::new() });
        self.say(server, &lore::callout("respawn", &line).unwrap_or(line.clone()));
        if Mode::Off == self.mode(server) {
            // (Vergil being off on a server never stops a respawn: it's a server command, not moderation)
        }
    }

    /// A player moved to a team for the Discord bot's Sides: the console's `team`, never while a `!respawn` was
    /// made in the last 6 s (its two moves would cross). False when it isn't sent (tried again at the next look).
    pub fn move_to_team(&mut self, server: i64, player: &str, team: &str) -> bool {
        if self.respawned.values().any(|at| at.elapsed() < std::time::Duration::from_secs(6)) || !self.servers.contains_key(&server) {
            return false;
        }
        let lines = vec![Line::new("team", &[player, team], Some("Huragok"))];
        self.send(server, lines, Some(&format!("side {player}")), true, Then::Nothing);
        true
    }

    // ---- voice (B2: the one write into a server's dedicated.toml) --------------------------------------------------

    fn toggle(&mut self, cx: &Cx<'_>, c: &mut Caller, name: &str, rest: &str) {
        let Some(server) = c.server else {
            c.reply("The voice toggles are for the server they're typed on.");
            return;
        };
        let (key, label) = match name {
            "toggleglobal" => ("voice_global", "global voice (V)"),
            "toggleteam" => ("voice_team", "team voice (B)"),
            "toggleproxy" => ("voice_proximity", "proximity voice (N)"),
            _ => ("voice", "voice chat"),
        };
        let p = self.settings.prefix.clone();
        let mut wanted: Option<bool> = None;
        let mut length: Option<u64> = None;
        if name == "togglevoice" {
            if !rest.trim().is_empty() {
                c.reply(format!("Use: {p}togglevoice (voice off for 10 minutes, then back on by itself; typed again, it's back on now)"));
                return;
            }
            // Off for VOICE_OFF, or back on now: whichever way it isn't
            let was = cx.files.voice(server).ok().and_then(|file| file.keys.get(key).map(|(on, _, _)| *on)).unwrap_or(true);
            (wanted, length) = if was { (Some(false), Some(VOICE_OFF)) } else { (Some(true), None) };
        } else {
            for word in rest.split_whitespace().map(str::to_lowercase) {
                match word.as_str() {
                    "on" | "off" if wanted.is_none() => wanted = Some(word == "on"),
                    w if is_time(w) && length.is_none() => match crate::time::parse_time(w) {
                        Ok(t) => length = Some(t),
                        Err(why) => {
                            c.reply(why.to_string());
                            return;
                        }
                    },
                    _ => {
                        c.reply(format!("Use: {p}{name} [on | off] [time] (alone it switches over and stays; a time such as 10m switches it back once that's up)"));
                        return;
                    }
                }
            }
        }
        let by = c.name.clone();
        match self.voice_switch(cx, server, key, label, wanted, length, &by) {
            Ok(notes) if notes.is_empty() => {}
            Ok(notes) => c.reply(notes.iter().map(|n| format!("Note: {n}.")).collect::<Vec<_>>().join(" ")),
            Err(why) => c.reply(why),
        }
    }

    /// A voice key switched on a server (the voice toggles, B2; an event rule's `voice` step): `wanted` on or off
    /// (none: the other way from now), for `length` seconds then back by itself (none: it stays), said in game as
    /// `by`'s. The notes to tell whoever asked (voice off altogether, nobody hears anyone, applies at the next
    /// restart), or why nothing changed, as a sentence.
    #[allow(clippy::too_many_arguments)] // a switch's parts
    pub(super) fn voice_switch(&mut self, cx: &Cx<'_>, server: i64, key: &str, label: &str, wanted: Option<bool>, length: Option<u64>, by: &str) -> Result<Vec<String>, String> {
        let file = match cx.files.voice(server) {
            Ok(file) => file,
            Err(why) => return Err(format!("Couldn't: {why}")),
        };
        let (was, own, inherited) = file.keys.get(key).copied().unwrap_or((true, false, true));
        let timer = self.db("a voice toggle", cx.book.toggle(server, key));
        let timer = timer.filter(|t| t.value == was); // changed since by someone else: not this timer's now
        let now_on = wanted.unwrap_or(!was);
        if now_on == was && timer.is_none() && length.is_none() {
            return Err(format!("{} is already {} on {}.", capital(label), if was { "on" } else { "off" }, self.server_name(server)));
        }
        // Whether the block set the key itself before the toggles first touched it (voice_toggled): a key a toggle wrote
        // isn't the host's
        let own_before = self.db("a voice toggle", cx.book.toggled(server, key)).unwrap_or(own);
        let now = cx.clock.wall;
        if now_on != was {
            // A key the toggles wrote, switched back for good to what [defaults] gives, comes out again
            let take_out = !own_before && length.is_none() && now_on == inherited;
            let result = cx.files.set_voice(server, key, if take_out { None } else { Some(now_on) });
            if let Err(why) = result {
                return Err(format!("Couldn't change dedicated.toml: {why}"));
            }
            let result = if take_out { cx.book.drop_toggled(server, key) } else { cx.book.set_toggled(server, key, own, now) };
            self.db("a voice toggle", result);
        }
        let before = match (&timer, now_on == was) {
            (Some(t), true) => t.before.unwrap_or(was),
            _ => was,
        };
        let result = match length {
            Some(t) => cx.book.set_toggle(&crate::book::ToggleRow {
                server,
                key: key.to_owned(),
                value: now_on,
                before: Some(before),
                had_own: own_before,
                until: now + t as i64,
                by_name: by.to_owned(),
                time: now,
            }),
            // No time: it stays as it is now, and a timer running for it is done with
            None => cx.book.drop_toggle(server, key),
        };
        self.db("a voice toggle", result);
        let spoken = length.map(|t| format!(" for {}", describe_time(t))).unwrap_or_default();
        let line = format!("{by} turned {label} {}{spoken}.", if now_on { "on" } else { "off" });
        let line = lore::callout(if now_on { "voice on" } else { "voice off" }, &line).unwrap_or(line);
        self.say(server, &line);
        self.log(Level::Info, Some(server), "voice", format!("{by} turned {label} {}{spoken}", if now_on { "on" } else { "off" }));
        let mut notes = Vec::new();
        if key != "voice" && !file.keys.get("voice").is_none_or(|(on, _, _)| *on) {
            notes.push("voice chat is off on this server altogether (voice = false), so nobody hears any key until it's on".to_owned());
        } else if key != "voice" && !now_on && ["voice_global", "voice_team", "voice_proximity"].iter().filter(|k| **k != key).all(|k| !file.keys.get(*k).is_none_or(|(on, _, _)| *on)) {
            notes.push("V, B and N are all off now: nobody hears anyone".to_owned());
        }
        if !file.auto_reload {
            notes.push("its file has auto_reload off, so this (and putting it back) applies at the next restart".to_owned());
        }
        Ok(notes)
    }
}

/// A staff command's ledger row as `!whois` says it: "moved to a team", "let through the VPN block".
fn staff_kind(kind: &str) -> &str {
    match kind {
        "team" => "moved to a team",
        "vpnallow" => "let through the VPN block",
        "vpnrevoke" => "VPN allowance taken back",
        other => other,
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// A near miss of a list's name ("did you mean"): one letter off, or one in, or one out.
pub(super) fn near(name: &str, word: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (plain(name).chars().collect(), plain(word).chars().collect());
    if a.len().abs_diff(b.len()) > 1 || a == b {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut previous = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let here = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(previous + usize::from(a[i - 1] != b[j - 1]));
            previous = here;
        }
    }
    row[b.len()] <= 1 || (a.len() >= 5 && row[b.len()] <= 2)
}
