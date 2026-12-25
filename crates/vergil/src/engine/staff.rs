//! The ONI RCON package's commands (`design/commands.md`): team moves and `!shuffle` (D32), the staff commands
//! `!savegame`, `!cancelrestart` and `!sayall` (C3, C4, C8), `!source` (P45), and who may use each command, changed
//! under D47's rule. Behaviour from ONI RCON's spec, `design/oni-rcon/04` (F1 TEAM, F3 SHUFFLE TEAMS, broadcast) and
//! `12-decisions.md` §3; the console's words as Project Reclaimer 0.10.12 answers them (checked 3 December 2026).
//!
//! Each goes through Vergil as every command does: its own rank (the host's, from the rank review of 3 December 2026;
//! `!source` for everyone), and what changes something on a server on the ledger (`team`, `shuffle`, `save`) with the
//! server's answer. A `[Server]` line on every server is logged as `!say`'s is, not put on the ledger.

use super::commands::Caller;
use super::{Cx, Effect, Level, Line, Then, Vergil};
use crate::book::NewAction;
use crate::command::{COMMANDS, DISCORD_OWN, TEAMS, any_spec, discord_spec, shown_command};
use crate::find::Scope;
use crate::rank::{Needs, Rank, may_change};
use crate::tag::{CHAT_LINE, wrap};

/// Huragok's licence, as `!source` says it: the workspace's own `license` field (AGPL-3.0-or-later since the first
/// publication, P44), so it follows the field by itself.
pub const LICENCE: &str = env!("CARGO_PKG_LICENSE");

/// One command, as the window, `huragok commands` and the rank review list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRow {
    /// What's typed after the prefix.
    pub name: String,
    /// What follows it.
    pub usage: String,
    /// What it does.
    pub help: String,
    /// Its own default rank.
    pub default: Rank,
    /// Who may use it now: the host's choice over the default, `off`, or the default.
    pub needs: Needs,
    /// The host changed it from its default.
    pub changed: bool,
    /// Not built yet: what it's built with.
    pub later: Option<String>,
    /// One of the Discord bot's: typed in game (`!calladmin`…, listed while the bot runs), or Discord's own command or
    /// button (`/note`, `/server-stop`: always listed, so its rank can be set before the bot runs).
    pub bot: bool,
}

/// A team's word as players read it: `Blue`.
fn titled(team: &str) -> String {
    let mut chars = team.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl Vergil {
    /// The server a command acts on: where it was typed (or the server Discord's box named, or the local connection's
    /// request), its console connected. `None` (and said why) otherwise.
    pub(super) fn this_server(&self, c: &mut Caller, name: &str) -> Option<i64> {
        let p = self.settings.prefix.clone();
        let Some(server) = c.server else {
            c.reply(format!("{p}{name} is for the server it's typed on: name the server."));
            return None;
        };
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            c.reply(format!("{}'s console isn't connected now: nothing was sent.", self.server_name(server)));
            return None;
        }
        Some(server)
    }

    /// A staff command's line on the ledger, recorded as it's decided (before the server answers), and sent unless all
    /// of Huragok holds back (`dry_run`): whether it was sent.
    #[allow(clippy::too_many_arguments)] // the ledger's parts and the command
    fn staff_act(&mut self, cx: &Cx<'_>, c: &Caller, kind: &str, player: Option<(i64, String)>, server: i64, reason: &str, line: Line, what: &str, done: Option<String>) -> bool {
        let dry = self.settings.all_dry;
        let record = NewAction {
            time: cx.clock.wall,
            kind: kind.to_owned(),
            player: player.as_ref().map(|(key, _)| *key),
            server: Some(server),
            on_server: Some(server),
            reach: "one",
            by_player: c.key,
            by_name: c.name.clone(),
            by_rank: Some(c.rank.word().to_owned()),
            by_member: c.member.clone(),
            source: c.source.to_owned(),
            reason: reason.to_owned(),
            dry_run: dry,
            ok: true,
            reply: dry.then(|| "dry run: not sent".to_owned()),
            picked_as: player.map(|(_, picked)| picked).filter(|p| !p.is_empty()),
            ..NewAction::default()
        };
        let result = cx.book.record(&record);
        let action = self.db("an action", result);
        self.acts += 1;
        let server_name = self.server_name(server);
        if dry {
            self.log(Level::Info, Some(server), "staff", format!("would {what} on {server_name} (dry run) by {} via {}", c.name, c.source));
            return false;
        }
        self.log(Level::Info, Some(server), "staff", format!("{} ({}) asked to {what} on {server_name}", c.name, c.rank.word()));
        self.send(server, vec![line], None, false, Then::Staff { action, caller: c.caller(), what: what.to_owned(), done });
        true
    }

    /// `!shuffle`: Project Reclaimer's own `shuffle` on this server, onto the teams in play at random, in even sizes. It
    /// refuses a game without teams or with fewer than two players, in its own words.
    pub(super) fn shuffle(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let Some(server) = self.this_server(c, "shuffle") else { return };
        let line = Line::new("shuffle", &[], Some(&c.name));
        let sent = self.staff_act(cx, c, "shuffle", None, server, "", line, "shuffle the teams", None);
        let name = self.server_name(server);
        c.reply(if sent { format!("Shuffling the teams on {name}.") } else { format!("Shuffling the teams on {name}: a dry run, only recorded.") });
    }

    /// `!team <player> <team>`: the console's `team`, wherever they're on. Its answer only says the move is on its way
    /// (0.10.12: "Moving Recomp to Blue team."); the game says in chat whether it went (it refuses one that would empty
    /// a team mid-round), and `players` shows it.
    pub(super) fn team(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        let rest = rest.trim();
        let usage = format!("Use: {p}team <player> <{}>", TEAMS.join(" | "));
        let Some((who, team)) = rest.rsplit_once(char::is_whitespace).map(|(who, team)| (who.trim(), team.trim().to_lowercase())) else {
            c.reply(usage);
            return;
        };
        if who.is_empty() {
            c.reply(usage);
            return;
        }
        if !TEAMS.contains(&team.as_str()) {
            c.reply(format!("'{team}' isn't a team: {}.", TEAMS.join(", ")));
            return;
        }
        // The start of a name moves nobody: only a command that lifts acts on one (find.rs; the audit of 7 December
        // 2026, A11: `!team bra blue` moved Bravo)
        let Some((target, picked, _)) = self.target(cx, c, who, Scope::Any, false, &|_| false) else { return };
        let Some((server, server_name, _)) = target.on.clone() else {
            c.reply(format!("{} isn't on a server now.", self.shown(&target, &picked, c.server)));
            return;
        };
        if !self.is_self(cx, c, &target.id)
            && let Some(why) = self.outranks(cx, c, &target)
        {
            c.reply(why);
            return;
        }
        if !self.servers.get(&server).is_some_and(|s| s.connected) {
            c.reply(format!("{server_name}'s console isn't connected now: nothing was sent."));
            return;
        }
        let key = self.db("a player", cx.book.player_key(&target.id, &target.name, cx.clock.wall));
        let shown = self.shown(&target, &picked, c.server);
        let colour = titled(&team);
        let line = Line::new("team", &[&target.id, &team], Some(&c.name));
        let what = format!("move {} to {colour} team", target.name);
        let reason = format!("to {colour} team");
        let sent = self.staff_act(cx, c, "team", (key != 0).then(|| (key, picked.clone())), server, &reason, line, &what, None);
        c.reply(if sent {
            format!("Moving {shown} to {colour} team: the game says in chat whether it went.")
        } else {
            format!("Moving {shown} to {colour} team: a dry run, only recorded.")
        });
    }

    /// `!savegame`: the console's `state save` now, as a restart does first (D41): it answers once the game is on disk,
    /// then announces `saved`. With `restore_state` on, the server carries on from there after a restart or a crash.
    pub(super) fn save_game(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let Some(server) = self.this_server(c, "savegame") else { return };
        let name = self.server_name(server);
        let line = Line::new("state", &["save"], Some(&c.name));
        let done = Some(format!("{name}'s game is saved."));
        let sent = self.staff_act(cx, c, "save", None, server, "", line, "save the game", done);
        c.reply(if sent { format!("Saving {name}'s game: it answers once it's on disk.") } else { format!("Saving {name}'s game: a dry run, only recorded.") });
    }

    /// `!cancelrestart`: this server's restart called off, as the window's Cancel and Discord's Call off do: its
    /// countdown, or the restart planned after this game (C4; `!restartserver gameover` plans one). The Superintendent
    /// answers; a refusal is told back.
    /// `!keepteam <player>`: team balance never moves them, on any server (the keep list, `balance.keep`, by player
    /// ID), or, if they're on it, may move them again; says which (asked 4 December 2026, decided 22
    /// December). The service writes the list as a player card's switch does ([`Effect::KeepTeam`]).
    pub(super) fn keepteam(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        if rest.trim().is_empty() {
            c.reply(format!("Use: {p}keepteam <player>"));
            return;
        }
        let Some((target, picked, _)) = self.target(cx, c, rest, Scope::Seen, false, &|_| false) else { return };
        if !crate::tag::is_player_id(&target.id) {
            c.reply(format!("{picked} names no player."));
            return;
        }
        let keep = !self.settings.balance_keep.iter().any(|kept| kept.eq_ignore_ascii_case(&target.id));
        self.out.push(Effect::KeepTeam { player: target.id.clone(), keep, by: c.name.clone(), caller: c.caller() });
        let who = self.shown(&target, &picked, c.server);
        c.reply(if keep {
            format!("{who} is never moved by team balance now (the keep list); {p}keepteam again takes them off it.")
        } else {
            format!("{who} may be moved by team balance again (off the keep list).")
        });
    }

    pub(super) fn cancel_restart(&mut self, c: &mut Caller) {
        let Some(server) = c.server else {
            c.reply(format!("{}cancelrestart is for the server it's typed on: name the server.", self.settings.prefix));
            return;
        };
        self.out.push(Effect::CallOffRestart { server, by: c.name.clone(), caller: c.caller() });
        let name = self.server_name(server);
        self.log(Level::Info, Some(server), "staff", format!("{} ({}) asked to call off {name}'s restart", c.name, c.rank.word()));
        c.reply(format!("Calling off {name}'s restart, if one is coming."));
    }

    /// `!sayall <text>`: a `[Server]` line on every server whose console is connected, as `!say` sends it on one (for
    /// whoever typed it, so each server's announcement names them): C8.
    pub(super) fn say_all(&mut self, c: &mut Caller, rest: &str) {
        let text: String = rest.chars().filter(|ch| !ch.is_control()).collect();
        let text = text.trim().to_owned();
        if text.is_empty() {
            c.reply(format!("Use: {}sayall <text>", self.settings.prefix));
            return;
        }
        let servers: Vec<i64> = self.servers.values().filter(|s| s.connected).map(|s| s.id).collect();
        if servers.is_empty() {
            c.reply("No server's console is connected: nothing was sent.");
            return;
        }
        for server in &servers {
            let lines = wrap(&text, CHAT_LINE).into_iter().map(|line| Line::new("say", &[&line], Some(&c.name))).collect();
            self.send(*server, lines, None, false, Then::Told { caller: None });
        }
        let count = servers.len();
        self.log(Level::Info, None, "say", format!("{} ({}) said on every server ({count}): {text}", c.name, c.rank.word()));
        c.reply(format!("Said on {count} server{}.", if count == 1 { "" } else { "s" }));
    }

    /// `!source`: where Huragok's source is and its licence, for everyone (P45: the AGPL's section 13 met in game). The
    /// link is the setting `source.url`, the original's by default (`lore::credits::SOURCE`); one made empty is said
    /// plainly.
    /// Asked anywhere but in game (Discord's `/source`, where P45 puts the bot's help and about text), the credits
    /// follow (P46, `lore::credits`): who made it, ONI RCON's credit, rcburke92's, the disclaimer and Microsoft's
    /// notice; a game's chat keeps to the one line.
    pub(super) fn source_command(&mut self, c: &mut Caller) {
        let url = self.settings.source_url.trim();
        let said = if url.is_empty() {
            format!("Huragok runs these servers. Its source isn't published yet; its licence is {LICENCE}.")
        } else {
            format!("Huragok runs these servers. Its source: {url} (licence {LICENCE}).")
        };
        if c.source == "command" {
            c.reply(said);
        } else {
            c.reply(format!("{said}\n{}", lore::credits::for_discord()));
        }
    }

    // ---- who may use each command (D45, D47) ------------------------------------------------------------------------

    /// Every command, built or not, with who may use it now; then the bot's own typed in game while it runs; then
    /// Discord's own commands and buttons.
    pub fn command_table(&mut self, cx: &Cx<'_>) -> Vec<CommandRow> {
        let ranks = self.db("the commands' ranks", cx.book.command_ranks());
        let row = |name: &str, usage: &str, help: &str, default: Rank, later: Option<&str>, bot: bool| {
            let set = ranks.get(name).copied();
            CommandRow {
                name: name.to_owned(),
                usage: usage.to_owned(),
                help: help.to_owned(),
                default,
                needs: set.unwrap_or(Needs::Rank(default)),
                changed: set.is_some_and(|set| set != Needs::Rank(default)),
                later: later.map(str::to_owned),
                bot,
            }
        };
        let mut rows: Vec<CommandRow> = COMMANDS.iter().map(|s| row(s.name, s.usage, s.help, s.rank, s.later, false)).collect();
        rows.extend(self.bot_commands.iter().map(|b| row(b.name, b.usage, b.help, b.rank, None, true)));
        rows.extend(DISCORD_OWN.iter().map(|d| row(d.key, "", d.help, d.rank, None, true)));
        rows
    }

    /// Who may use a command changed by `c`: a rank, `off`, or `default` (its own again). D47, fixed in code: faculty
    /// or above, at least the rank it's set to now, and never above their own. Whether it changed; what happened is
    /// told.
    pub(super) fn command_rank_set(&mut self, cx: &Cx<'_>, c: &mut Caller, command: &str, rank: &str) -> bool {
        let p = self.settings.prefix.clone();
        let command = command.trim().trim_start_matches(p.as_str()).to_lowercase();
        let bot = self.bot_commands.iter().find(|b| b.name == command).map(|b| b.rank);
        let Some(default) = any_spec(&command).map(|s| s.rank).or(bot).or_else(|| discord_spec(&command).map(|d| d.rank)) else {
            c.reply(format!("There's no {}.", shown_command(&p, &command)));
            return false;
        };
        let ranks = self.db("the commands' ranks", cx.book.command_ranks());
        let change = match RankChange::plan(&ranks, c.rank, &command, default, rank, &p) {
            Ok(change) => change,
            Err(why) => {
                c.reply(why);
                return false;
            }
        };
        if change.same() {
            if change.stored.is_none() && change.had_row {
                self.db("the commands' ranks", cx.book.set_command_rank(&command, None)); // a row saying its default
            }
            c.reply(change.said());
            return false;
        }
        if !self.db("the commands' ranks", cx.book.set_command_rank(&command, change.stored).map(|()| true)) {
            c.reply("Not changed: the database couldn't be written (said in the log).");
            return false;
        }
        let text = format!("{} ({}) set who may use {}: {} -> {}", c.name, c.rank.word(), change.shown, said(change.before), said(change.after));
        self.log(Level::Info, None, "rank", text);
        c.reply(change.said());
        true
    }
}

/// One command's rank changed, as planned under D47 before anything is written: by Vergil for the window and the
/// terminal, and by Discord's `/huragok setup` page (decided 3 December 2026), so both say and keep the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankChange {
    /// Its key in `command_ranks` (`kick`, `/note`).
    pub command: String,
    /// As people read it (`!kick`, `/note`).
    pub shown: String,
    /// Who may use it now.
    pub before: Needs,
    /// Who may use it after.
    pub after: Needs,
    /// What `command_ranks` keeps: `None` is no row (its own default again, so a later change of the default reaches it).
    pub stored: Option<Needs>,
    /// It has a row now.
    pub had_row: bool,
}

impl RankChange {
    /// `wanted` (a rank, `off`, or `default`) for `command` (its own `default`), asked by someone of rank `caller`,
    /// with the rows set now: the change, or why not, as a sentence.
    pub fn plan(set: &std::collections::HashMap<String, Needs>, caller: Rank, command: &str, default: Rank, wanted: &str, prefix: &str) -> Result<RankChange, String> {
        let typed = wanted.trim().to_lowercase();
        let to = if typed == "default" {
            None
        } else {
            match Needs::parse(&typed) {
                Some(needs) => Some(needs),
                None => return Err(format!("'{}' isn't a rank: everyone, member, probationary, moderator, admin, faculty, host, off or default.", wanted.trim())),
            }
        };
        let before = set.get(command).copied().unwrap_or(Needs::Rank(default));
        let after = to.unwrap_or(Needs::Rank(default));
        if let Some(why) = may_change(caller, command, before, after) {
            return Err(format!("Not changed: {why}"));
        }
        Ok(RankChange {
            command: command.to_owned(),
            shown: shown_command(prefix, command),
            before,
            after,
            stored: to.filter(|needs| *needs != Needs::Rank(default)),
            had_row: set.contains_key(command),
        })
    }

    /// Nothing to change: it's that already.
    pub fn same(&self) -> bool {
        self.before == self.after
    }

    /// What's said: "!kick is for admins and up now (was for moderators and up).", or that it's so already.
    pub fn said(&self) -> String {
        if self.same() {
            format!("{} is {} already.", self.shown, said(self.after))
        } else {
            format!("{} is {} now (was {}).", self.shown, said(self.after), said(self.before))
        }
    }
}

/// Who may use a command, as a sentence ends it: "for admins and up", "for everyone", "switched off".
pub fn said(needs: Needs) -> String {
    match needs {
        Needs::Off => "switched off".to_owned(),
        Needs::Rank(Rank::Player) => "for everyone".to_owned(),
        Needs::Rank(Rank::Host) => "for the host".to_owned(),
        Needs::Rank(rank) => format!("for {} and up", rank.plural()),
    }
}
