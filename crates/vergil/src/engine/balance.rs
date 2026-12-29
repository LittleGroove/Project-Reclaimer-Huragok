//! Team balance, wired (D44, P19, C2; `design/team-balance.md`): [`crate::balance`] decides, this carries it out. Each
//! server's is off until its own setting (`team_balance`) turns it on; `!balance` runs it once on demand without
//! turning it on. Behaviour from ONI RCON's spec, `design/oni-rcon/08` (Studio templates, "Team balance").
//!
//! - **Fresh players**: a decision is made as a `players` reply comes in (the service's every 30 s, Vergil's own),
//!   never on an old one: while it's on, Vergil asks every [`POLL`] so a dead player is seen dead.
//! - **Through Vergil**: each move is the console's `team`, on the ledger (kind `team`, "to Blue team (team balance:
//!   Red 6, Blue 4)"), as Vergil's own or as whoever asked for balance once; the player moved is told why. All of
//!   Huragok holding back (`dry_run`) only records it.
//! - **Never fighting another mover**: the server's own balance (`round_balance`) or deal (`auto`, in the lobby), the
//!   bot's Sides (a player kept on their side), a `!respawn` under way (its two team moves).

use std::time::{Duration, Instant};

use serde_json::Value;

use super::commands::Caller;
use super::{Cx, Level, Line, Then, Vergil};
use crate::balance::{AGAIN, HOLD, Kept, Look, ONCE_FOR, OwnTeams, POLL, Seat, Stage, Verdict, said, titled};
use crate::book::NewAction;
use crate::rank::Rank;

/// Balance once (C2), under way on a server: who asked, until when, and what it's moved.
#[derive(Clone, Debug)]
pub(super) struct Once {
    /// Who asked, as the ledger names them.
    by_name: String,
    by_key: Option<i64>,
    by_rank: Rank,
    by_member: Option<String>,
    source: &'static str,
    /// Who to tell how it went: (server, player ID).
    caller: Option<(i64, String)>,
    /// It stops then, even or not.
    until: Instant,
    /// Those it moved, by name.
    moved: Vec<String>,
}

/// Who a move is for: Vergil's own (team balance on) or whoever asked for balance once.
struct Mover {
    name: String,
    key: Option<i64>,
    rank: Option<String>,
    member: Option<String>,
    source: String,
    caller: Option<(i64, String)>,
    reason: &'static str,
}

impl Vergil {
    /// A server's team balance switched on or off (its own setting, `team_balance`: off until turned on, P19).
    pub fn set_team_balance(&mut self, server: i64, on: bool) {
        let Some(view) = self.servers.get_mut(&server) else { return };
        if view.balance_on != on {
            view.balance_on = on;
            let name = view.name.clone();
            self.log(Level::Info, Some(server), "balance", format!("team balance is {} on {name}", if on { "on" } else { "off" }));
        }
    }

    /// Whether a server's team balance is on.
    pub fn team_balance(&self, server: i64) -> bool {
        self.servers.get(&server).is_some_and(|s| s.balance_on)
    }

    /// What a server's `status` says (the service's look every 30 s), asked at `asked` (Vergil's clock): what it plays
    /// (the findings' quiet modes, P17), where its game is (`server_phase`), and its own team settings (`teams`), which
    /// Huragok's balance stays out of the way of. It's handed over after its answer came, so a `phase` (or
    /// `server_phase`) event heard since it was asked is newer: its phase and what it plays stay the event's, never
    /// rewound (the audit of 7 December 2026, D1: a game "started" twice).
    pub fn status_read(&mut self, cx: &Cx<'_>, server: i64, status: &Value, asked: Instant) {
        self.stamp(cx);
        let word = |key: &str| status.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        self.playing(server, &word("map"), &word("mode"));
        let (phase_old, server_phase_old) = self
            .servers
            .get(&server)
            .map_or((false, false), |view| (view.phase_heard.is_some_and(|at| at > asked), view.server_phase_heard.is_some_and(|at| at > asked)));
        if self.servers.contains_key(&server) {
            self.rules_status(cx, server, status, !phase_old, !server_phase_old);
        }
        let Some(view) = self.servers.get_mut(&server) else { return };
        if let Some(phase) = status.get("server_phase").and_then(Value::as_str).filter(|_| !server_phase_old) {
            view.server_phase = Some(phase.to_owned());
        }
        if let Some(phase) = status.get("phase").and_then(Value::as_str).filter(|_| !phase_old) {
            view.phase = Some(phase.to_owned());
        }
        let Some(own) = OwnTeams::of(status) else { return };
        let was = view.own_teams.replace(own.clone());
        if own.round_balance && view.balance_on && was.is_none_or(|w| !w.round_balance) {
            let name = view.name.clone();
            self.log(Level::Info, Some(server), "balance", format!("{name} evens its own teams during a round (round_balance in its dedicated.toml): Huragok's team balance stays out there"));
        }
    }

    /// The server's own team settings in words, when they keep Huragok's balance out (the window's line beside the
    /// switch); `""` otherwise.
    pub fn balance_note(&self, server: i64) -> String {
        match self.servers.get(&server).and_then(|s| s.own_teams.as_ref()) {
            Some(own) if own.round_balance => {
                "Its dedicated.toml's round_balance evens its teams during a round: Huragok's balance stays out of this server.".to_owned()
            }
            Some(own) if own.deals() => {
                format!("Its dedicated.toml deals the teams before each game (auto = \"{}\"): Huragok's balance waits for the round.", own.auto)
            }
            _ => String::new(),
        }
    }

    /// Who's on a server, as the balance sees them: each one's team, whether they're down, and why they're never moved.
    fn seats(&mut self, cx: &Cx<'_>, server: i64, kept: bool) -> Vec<Seat> {
        let Some(view) = self.servers.get(&server) else { return Vec::new() };
        let players: Vec<super::Player> = view.players.values().cloned().collect();
        let sides = self.bot_commands.iter().any(|b| b.name == "side");
        let keep = self.settings.balance_keep.clone();
        // The ranks never moved: `balance.keep_rank` and above (admin unless the host sets it); a server's own admins too
        let kept_rank = self.settings.balance_keep_rank;
        players
            .into_iter()
            .map(|p| {
                let kept = if !kept {
                    None
                } else if p.admin || self.rank(cx, &p.id) >= kept_rank {
                    Some(Kept::Admin)
                } else if keep.iter().any(|k| k.eq_ignore_ascii_case(&p.id)) {
                    Some(Kept::Listed)
                } else if sides && self.db("a side", cx.book.side_on(&p.id)) {
                    Some(Kept::Side)
                } else {
                    None
                };
                Seat {
                    id: p.id.clone(),
                    name: if p.name.is_empty() { format!("#{}", p.number) } else { p.name.clone() },
                    team: p.team.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_lowercase),
                    alive: p.alive,
                    since: p.since,
                    number: p.number,
                    kept,
                }
            })
            .collect()
    }

    /// What the balance makes of a server now (noting when its teams went uneven). `once`: for balance once, which
    /// acts at once on the gap (decided 4 December 2026); team balance's own looks wait [`HOLD`].
    fn balance_verdict(&mut self, cx: &Cx<'_>, server: i64, kept: bool, once: bool) -> Verdict {
        let seats = self.seats(cx, server, kept);
        let Some(view) = self.servers.get_mut(&server) else { return Verdict::NoTeams };
        let stage = Stage::of(view.server_phase.as_deref(), view.phase.as_deref());
        let own = view.own_teams.clone();
        let hold = if once { Duration::ZERO } else { HOLD };
        view.balance.look(cx.clock.mono, &Look { seats: &seats, stage, own: own.as_ref(), hold })
    }

    /// A fresh `players` reply: the teams looked at, and, where it's on or asked for once, a move made.
    pub(super) fn balance_look(&mut self, cx: &Cx<'_>, server: i64) {
        let Some(view) = self.servers.get_mut(&server) else { return };
        view.players_at = Some(cx.clock.mono);
        let acting = view.balance_on || view.once.is_some();
        let once = view.once.is_some();
        let verdict = self.balance_verdict(cx, server, acting, once);
        if !acting {
            return;
        }
        // A `!respawn` is two team moves in a row: never one of balance between them
        let respawning = self.respawned.values().any(|at| cx.clock.mono.saturating_duration_since(*at) < std::time::Duration::from_secs(6));
        match verdict {
            Verdict::Move { id, name, from, to, counts, dead } if !respawning => self.balance_move(cx, server, &id, &name, &from, &to, &counts, dead),
            Verdict::Move { .. } | Verdict::Holding { .. } | Verdict::Resting { .. } | Verdict::NotNow(_) | Verdict::ServerDeals(_) => {}
            ended => {
                if self.servers.get(&server).is_some_and(|s| s.once.is_some()) {
                    let words = self.balance_words(server, &ended);
                    self.once_over(server, &words);
                }
            }
        }
    }

    /// One player moved by the balance: the console's `team`, on the ledger, the player told why.
    #[allow(clippy::too_many_arguments)] // the move and what it's for
    fn balance_move(&mut self, cx: &Cx<'_>, server: i64, id: &str, name: &str, from: &str, to: &str, counts: &crate::balance::Counts, dead: bool) {
        let Some(view) = self.servers.get_mut(&server) else { return };
        let mover = match &view.once {
            Some(once) => Mover {
                name: once.by_name.clone(),
                key: once.by_key,
                // A rule's (the `balance` step) is the host's rule, never anyone's rank
                rank: (once.source != "rule").then(|| once.by_rank.word().to_owned()),
                member: once.by_member.clone(),
                source: once.source.to_owned(),
                caller: once.caller.clone(),
                reason: "balance once",
            },
            None => Mover { name: self.settings.name.clone(), key: None, rank: None, member: None, source: "balance".to_owned(), caller: None, reason: "team balance" },
        };
        view.balance.moved(cx.clock.mono, id);
        if let Some(once) = view.once.as_mut() {
            once.moved.push(name.to_owned());
        }
        let server_name = view.name.clone();
        let colour = titled(to);
        let teams = said(counts);
        let key = self.db("a player", cx.book.player_key(id, name, cx.clock.wall));
        let dry = self.settings.all_dry;
        let record = NewAction {
            time: cx.clock.wall,
            kind: "team".to_owned(),
            player: (key != 0).then_some(key),
            server: Some(server),
            on_server: Some(server),
            reach: "one",
            by_player: mover.key,
            by_name: mover.name.clone(),
            by_rank: mover.rank.clone(),
            by_member: mover.member.clone(),
            source: mover.source.clone(),
            reason: format!("to {colour} team ({}: {teams})", mover.reason),
            dry_run: dry,
            ok: true,
            reply: dry.then(|| "dry run: not sent".to_owned()),
            ..NewAction::default()
        };
        let result = cx.book.record(&record);
        let action = self.db("an action", result);
        self.acts += 1;
        let how = if dead { "dead" } else { "the newest on" };
        if dry {
            self.log(Level::Info, Some(server), "balance", format!("would move {name} ({how} {}) to {colour} team on {server_name}: {teams} (dry run)", titled(from)));
            return;
        }
        self.log(Level::Info, Some(server), "balance", format!("{} moves {name} ({how} {}) to {colour} team on {server_name}: {teams}", mover.name, titled(from)));
        let line = Line::new("team", &[id, to], Some(&mover.name));
        let what = format!("move {name} to {colour} team");
        self.send(server, vec![line], None, false, Then::Staff { action, caller: mover.caller, what, done: None });
        self.tell(server, id, &format!("You're moved to {colour} team to even the teams ({teams})."));
    }

    /// What a verdict means, as a sentence about the server.
    fn balance_words(&self, server: i64, verdict: &Verdict) -> String {
        let name = self.server_name(server);
        match verdict {
            Verdict::NoTeams => format!("{name} has no teams to even now: a free-for-all, fewer than two teams with players, or someone's team not read yet."),
            Verdict::Even(c) => format!("{name}'s teams are even ({}).", said(c)),
            Verdict::ServerBalances(c) => format!("{name} evens its own teams during a round (round_balance in its dedicated.toml), so Huragok's balance stays out ({}).", said(c)),
            Verdict::ServerDeals(c) => format!("{name} deals its own teams before each game (auto in its dedicated.toml): Huragok's balance waits for the round ({}).", said(c)),
            Verdict::NotNow(c) => format!("{name}'s game is starting or between rounds: team moves wait for the lobby or the round ({}).", said(c)),
            Verdict::Holding { counts, left } => format!("{name}'s teams are uneven ({}): a player moves once the gap has held a minute, in {} s.", said(counts), left.as_secs().max(1)),
            Verdict::Resting { counts, left } => format!("{name}'s teams are uneven ({}): the next move in {} s.", said(counts), left.as_secs().max(1)),
            Verdict::Nobody { counts, from } => format!(
                "{name}'s teams are uneven ({}), but nobody on {} can be moved: admins, the keep list and players the bot keeps on their side never are, nor anyone moved in the last {} minutes.",
                said(counts),
                titled(from),
                AGAIN.as_secs() / 60
            ),
            Verdict::Move { counts, .. } => format!("{name}'s teams are uneven ({}).", said(counts)),
        }
    }

    /// Balance once ends: whoever asked is told how it went.
    fn once_over(&mut self, server: i64, why: &str) {
        let Some(once) = self.servers.get_mut(&server).and_then(|s| s.once.take()) else { return };
        let moved = match once.moved.as_slice() {
            [] => "nobody was moved".to_owned(),
            [one] => format!("{one} was moved"),
            many => format!("{} were moved", many.join(", ")),
        };
        let line = format!("Balance once: {why} {}.", titled(&moved));
        self.log(Level::Info, Some(server), "balance", format!("balance once for {} ended: {why} ({moved})", once.by_name));
        if let Some((at, id)) = once.caller {
            self.tell(at, &id, &line);
        }
    }

    /// Every look due: while a server's balance is on or once is under way, who's on is read every [`POLL`]; balance
    /// once stops after [`ONCE_FOR`].
    pub(super) fn balance_tick(&mut self, cx: &Cx<'_>) {
        let now = cx.clock.mono;
        let over: Vec<i64> = self.servers.values().filter(|s| s.once.as_ref().is_some_and(|o| o.until <= now)).map(|s| s.id).collect();
        for server in over {
            let verdict = self.balance_verdict(cx, server, true, true);
            let words = self.balance_words(server, &verdict);
            self.once_over(server, &format!("it stopped after {} minutes. {words}", ONCE_FOR.as_secs() / 60));
        }
        let due: Vec<i64> = self
            .servers
            .values()
            .filter(|s| s.connected && (s.balance_on || s.once.is_some()) && s.players_at.is_none_or(|at| now.saturating_duration_since(at) >= POLL))
            .map(|s| s.id)
            .collect();
        for server in due {
            if let Some(view) = self.servers.get_mut(&server) {
                view.players_at = Some(now); // asked: the next ask waits for its answer or another POLL
            }
            self.ask_players(server);
        }
    }

    /// A server's console dropped or signed in again: who's on is read afresh, so the gap is timed again; balance once
    /// there ends.
    pub(super) fn balance_break(&mut self, server: i64) {
        let Some(view) = self.servers.get_mut(&server) else { return };
        view.balance.reset();
        view.players_at = None;
        if view.once.is_some() {
            self.once_over(server, "the server's console dropped.");
        }
    }

    /// `!balance` (C2): team balance run once on this server, by P19's rules, without turning it on: until its teams
    /// are even, at most [`ONCE_FOR`]. It acts at once on a gap of 2, without the minute's hold (staff asking have
    /// judged it already: decided 4 December 2026); dead first, the keeps, nobody twice and the rest
    /// stay.
    pub(super) fn balance_once(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        let Some(server) = self.this_server(c, "balance") else { return };
        // One at a time: a second ask would take over the first, whose asker would never hear how it went
        if let Some(by) = self.servers.get(&server).and_then(|s| s.once.as_ref()).map(|once| once.by_name.clone()) {
            c.reply(format!("Balance once is under way on {} already, asked for by {by}, who's told how it goes.", self.server_name(server)));
            return;
        }
        let verdict = self.balance_verdict(cx, server, true, true);
        let words = self.balance_words(server, &verdict);
        match verdict {
            Verdict::NoTeams | Verdict::Even(_) | Verdict::ServerBalances(_) | Verdict::Nobody { .. } => {
                c.reply(format!("{words} Nothing to do."));
                return;
            }
            _ => {}
        }
        let on = self.team_balance(server);
        if let Some(view) = self.servers.get_mut(&server) {
            view.once = Some(Once {
                by_name: c.name.clone(),
                by_key: c.key,
                by_rank: c.rank,
                by_member: c.member.clone(),
                source: c.source,
                caller: c.caller(),
                until: cx.clock.mono + ONCE_FOR,
                moved: Vec::new(),
            });
            view.players_at = None;
        }
        self.log(Level::Info, Some(server), "balance", format!("{} ({}) asked for balance once on {}", c.name, c.rank.word(), self.server_name(server)));
        self.ask_players(server);
        let counts = verdict.counts().map(said).unwrap_or_default();
        c.reply(format!(
            "Balancing {}'s teams once ({counts}): one player at a time from the biggest team to the smallest, dead players first, then the newest.{}",
            self.server_name(server),
            if on { " (Team balance is on here already.)" } else { "" }
        ));
    }

    /// The `balance` step of an event rule: team balance once on a server, by the same rules as `!balance`, its moves on
    /// the ledger as the rule's (source `rule`). What it came to, or why it didn't start.
    pub(super) fn balance_once_by_rule(&mut self, cx: &Cx<'_>, server: i64, rule: &str) -> Result<String, String> {
        if let Some(by) = self.servers.get(&server).and_then(|s| s.once.as_ref()).map(|once| once.by_name.clone()) {
            return Err(format!("skipped: balance once is under way on {} already, asked for by {by}", self.server_name(server)));
        }
        let verdict = self.balance_verdict(cx, server, true, true);
        let words = self.balance_words(server, &verdict);
        match verdict {
            Verdict::NoTeams | Verdict::Even(_) | Verdict::ServerBalances(_) | Verdict::Nobody { .. } => return Ok(format!("{words} Nothing to do.")),
            _ => {}
        }
        let name = self.settings.name.clone();
        if let Some(view) = self.servers.get_mut(&server) {
            view.once = Some(Once {
                by_name: name,
                by_key: None,
                by_rank: Rank::Player,
                by_member: None,
                source: "rule",
                caller: None,
                until: cx.clock.mono + ONCE_FOR,
                moved: Vec::new(),
            });
            view.players_at = None;
        }
        self.log(Level::Info, Some(server), "balance", format!("rule {rule} started balance once on {}", self.server_name(server)));
        self.ask_players(server);
        let counts = verdict.counts().map(said).unwrap_or_default();
        Ok(format!("balancing once ({counts})"))
    }
}
