//! Findings (D35, the ONI RCON package's D31 and P16-P18; `design/findings.md`): what Vergil notices on a server for
//! staff to look at, kept with its evidence, shown on the Moderation page and posted to Discord. Behaviour from ONI
//! RCON's spec, `design/oni-rcon/06` (the findings sections), never its code.
//!
//! ```text
//!   chat::hear("admin, ban zed please")  -> Heard::Accuses { target: "zed", how: Remove("ban") }
//!   lane.kick_vote(at, "Alice", "Zed", &who)  -> repeated kick votes, or two players trading them
//!   lane.kill(at, timed, "3", "7", &who)      -> a burst (a highlight), or a rate past anything human
//!   lane.cheat(at, who, "aim snapped")        -> the server's anti-cheat reporting a player
//!   lane.play(map, mode, name)                -> kills go quiet in Infection- and SWAT-style modes (P17)
//!   lane.reset()                              -> a link that dropped, a new game, `lagged`: counting starts again
//! ```
//!
//! Everything here is pure: the times are the server's own (`time`, seconds since 1970, whole seconds on 0.10.12),
//! compared only with each other, never with Huragok's clock; who's who comes from what's passed in.

pub mod chat;

use std::collections::{HashMap, HashSet, VecDeque};

/// What kind of finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Type {
    /// A player calling for staff, or for help.
    Call,
    /// A player asking staff to remove someone, or saying someone cheats.
    Accusation,
    /// Kick votes again and again against one player, or two players trading them.
    KickVotes,
    /// A run of kills: a highlight.
    KillBurst,
    /// Kills faster than anyone plays.
    KillRate,
    /// The server's anti-cheat reporting a player.
    AntiCheat,
}

impl Type {
    /// Every type, in the order the window and the settings list them.
    pub const ALL: [Type; 6] = [Type::Call, Type::Accusation, Type::KickVotes, Type::KillBurst, Type::KillRate, Type::AntiCheat];

    /// Its word, as `findings.kind` and the settings keep it.
    pub const fn word(self) -> &'static str {
        match self {
            Type::Call => "call",
            Type::Accusation => "accusation",
            Type::KickVotes => "kick_votes",
            Type::KillBurst => "kill_burst",
            Type::KillRate => "kill_rate",
            Type::AntiCheat => "anti_cheat",
        }
    }

    /// From its word.
    pub fn parse(word: &str) -> Option<Type> {
        Type::ALL.into_iter().find(|t| t.word() == word.trim())
    }

    /// As staff read it: "a call for staff".
    pub const fn said(self) -> &'static str {
        match self {
            Type::Call => "a call for staff",
            Type::Accusation => "an accusation",
            Type::KickVotes => "kick votes",
            Type::KillBurst => "a kill burst",
            Type::KillRate => "an unusual kill rate",
            Type::AntiCheat => "the anti-cheat",
        }
    }

    /// For staff to look at; else a highlight (a kill burst), which raises no alert.
    pub const fn review(self) -> bool {
        !matches!(self, Type::KillBurst)
    }

    /// About a player's own play, so it may act (D35): never a call or an accusation.
    pub const fn may_act(self) -> bool {
        matches!(self, Type::KickVotes | Type::KillBurst | Type::KillRate | Type::AntiCheat)
    }

    /// Its "act on findings" setting (`findings.act.<type>`): a word rule's id, none (off) by default.
    pub fn setting(self) -> Option<String> {
        self.may_act().then(|| format!("findings.act.{}", self.word()))
    }

    /// Why it's unverified on Project Reclaimer 0.10.12 (D31): the surface it reads couldn't be seen on a real server
    /// here. `None`: read as 0.10.12 says it.
    pub const fn unverified(self) -> Option<&'static str> {
        match self {
            Type::KillBurst | Type::KillRate => Some(
                "who killed whom: the kill event's killer and victim weren't seen on a real 0.10.12 server (two players fighting are needed)",
            ),
            Type::Call | Type::Accusation | Type::KickVotes | Type::AntiCheat => None,
        }
    }
}

/// Someone a finding names: their player ID when it's known for sure (one player only), and their name as said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Who {
    /// Their player ID ("" when nobody could be told apart for sure).
    pub id: String,
    /// Their name, as the server or the words said it.
    pub name: String,
}

impl Who {
    /// Someone by name only.
    pub fn named(name: &str) -> Who {
        Who { id: String::new(), name: name.to_owned() }
    }

    /// Whether they're known for sure (a player ID).
    pub fn known(&self) -> bool {
        !self.id.is_empty()
    }
}

/// A finding, as the lane noticed it (before it's kept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Noticed {
    /// Its type.
    pub kind: Type,
    /// Whom it's about: the accused, the one voted against, the killer, the player flagged.
    pub about: Option<Who>,
    /// Who brought it: the caller, the accuser, the other in a feud.
    pub by: Option<Who>,
    /// In a few words: "Repeated kick votes against Zed".
    pub title: String,
    /// What's behind it: counts, who, the server's words.
    pub detail: String,
    /// Whom acting on it would strike (D35: a player's own play only; never the accused).
    pub acts_on: Vec<Who>,
}

/// A kick vote's start, as the lane keeps it.
#[derive(Clone, Debug)]
struct VoteStart {
    at: f64,
    caller: String,
    target: String,
}

/// A kill, as the lane keeps it: who by their engine number (a game's own), or their player ID once known.
#[derive(Clone, Debug)]
struct KillSeen {
    at: f64,
    killer: String,
    victim: String,
}

/// Someone in a kill, as who's on says them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InGame {
    /// Their player ID ("" for a guest or someone not read yet).
    pub id: String,
    /// Their name.
    pub name: String,
    /// Their team (`None` in a free-for-all).
    pub team: Option<String>,
}

/// Kick votes counted over this.
pub const VOTE_WINDOW: f64 = 300.0;
/// Kick votes against one player in the window that make a finding.
pub const VOTES_REPEATED: usize = 3;
/// Each way, between two players, that make one.
pub const VOTES_EACH_WAY: usize = 2;
/// At most this many kick votes kept a server.
pub const VOTES_KEPT: usize = 128;
/// A burst: this many kills…
pub const BURST_KILLS: usize = 5;
/// …of at least this many players…
pub const BURST_VICTIMS: usize = 3;
/// …within this.
pub const BURST_WINDOW: f64 = 10.0;
/// A rate: this many kills…
pub const RATE_KILLS: usize = 12;
/// …of at least this many players…
pub const RATE_VICTIMS: usize = 6;
/// …within this.
pub const RATE_WINDOW: f64 = 3.0;
/// At most this many kills kept a server.
pub const KILLS_KEPT: usize = 512;
/// A call or a report: once this long a player and kind…
pub const CALL_EACH_PLAYER: f64 = 60.0;
/// …and once this long a topic.
pub const CALL_EACH_TOPIC: f64 = 120.0;
/// Kick votes: once this long a player or a pair.
pub const VOTES_EACH: f64 = 120.0;
/// A burst: once this long a killer…
pub const BURST_EACH_KILLER: f64 = 300.0;
/// …and once this long on a server.
pub const BURST_EACH_SERVER: f64 = 60.0;
/// A rate: once this long a killer.
pub const RATE_EACH_KILLER: f64 = 120.0;
/// The anti-cheat: once this long a player.
pub const CHEAT_EACH_PLAYER: f64 = 60.0;
/// Hold-backs remembered at most this long, and this many a server.
pub const HELD_FOR: f64 = 300.0;
/// See [`HELD_FOR`].
pub const HELD_KEPT: usize = 512;

/// Whether a mode or a server's name says Infection or SWAT (P17): `infection`, `infected`, `swat` or `fat kid` as a
/// word, any case, with a space, `_` or `-` between or none.
pub fn quiet(mode: &str, name: &str) -> bool {
    [mode, name].iter().any(|text| {
        let words: Vec<String> = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
        words.iter().any(|w| matches!(w.as_str(), "infection" | "infected" | "swat" | "fatkid"))
            || words.windows(2).any(|pair| pair[0] == "fat" && pair[1] == "kid")
    })
}

/// One server's findings lane: the kick votes and kills counted, and what's held back.
#[derive(Clone, Debug, Default)]
pub struct Lane {
    votes: VecDeque<VoteStart>,
    kills: VecDeque<KillSeen>,
    /// The game being played, and whether its kills are quiet: a change empties the kills.
    play: Option<(String, String, bool)>,
    last_burst: Option<f64>,
    /// Each hold-back's key, and until when (the server's time).
    held: HashMap<String, f64>,
}

impl Lane {
    /// A lane for a server, nothing counted.
    pub fn new() -> Lane {
        Lane::default()
    }

    /// Counting starts again (a link that dropped, a new game, `lagged`): the hold-backs stay, so a reconnect can't
    /// say the same twice.
    pub fn reset(&mut self) {
        self.votes.clear();
        self.kills.clear();
    }

    /// How much it keeps (the hold-backs and what's counted), for the tests of what's forgotten.
    pub fn kept(&self) -> usize {
        self.votes.len() + self.kills.len() + self.held.len()
    }

    /// Held back at `at`?
    fn holds(&self, key: &str, at: f64) -> bool {
        self.held.get(key).is_some_and(|until| at < *until)
    }

    /// Held back from `at` for `seconds`; old ones forgotten.
    fn hold(&mut self, key: String, at: f64, seconds: f64) {
        self.held.retain(|_, until| *until > at - HELD_FOR);
        if self.held.len() >= HELD_KEPT
            && let Some(oldest) = self.held.iter().min_by(|a, b| a.1.total_cmp(b.1)).map(|(k, _)| k.clone())
        {
            self.held.remove(&oldest);
        }
        self.held.insert(key, at + seconds);
    }

    /// Whether these hold-back keys allow a finding now; if so, each is held from now on.
    pub fn allow(&mut self, at: f64, keys: &[(String, f64)]) -> bool {
        if keys.iter().any(|(key, _)| self.holds(key, at)) {
            return false;
        }
        for (key, seconds) in keys {
            self.hold(key.clone(), at, *seconds);
        }
        true
    }

    /// The game being played (`phase`'s map and mode, the server's name): kills go quiet in Infection- and SWAT-style
    /// modes (P17), and a change of map, mode or that empties the kills counted. Whether its kills are quiet.
    pub fn play(&mut self, map: &str, mode: &str, name: &str) -> bool {
        let now = (map.to_lowercase(), mode.to_lowercase(), quiet(mode, name));
        if self.play.as_ref() != Some(&now) {
            self.kills.clear();
        }
        let is_quiet = now.2;
        self.play = Some(now);
        is_quiet
    }

    /// Whether kills are quiet now.
    pub fn is_quiet(&self) -> bool {
        self.play.as_ref().is_some_and(|p| p.2)
    }

    /// A kick vote started at `at`: `caller` against `target`, each by name as the vote said them (`who` tells them
    /// apart when one player alone has the name). Repeated votes against one player (3 in 5 minutes, from anyone), or
    /// two players trading them (2 each way): each a finding, held back 2 minutes for that player or pair.
    pub fn kick_vote(&mut self, at: f64, caller: &str, target: &str, who: &dyn Fn(&str) -> Who) -> Vec<Noticed> {
        let (caller, target) = (caller.trim(), target.trim().trim_matches(|c| c == '"' || c == '\''));
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        if caller.is_empty() || target.is_empty() || same(caller, target) || same(caller, "the server") {
            return Vec::new();
        }
        while self.votes.front().is_some_and(|v| at - v.at > VOTE_WINDOW) {
            self.votes.pop_front();
        }
        if self.votes.len() >= VOTES_KEPT {
            self.votes.pop_front();
        }
        self.votes.push_back(VoteStart { at, caller: caller.to_owned(), target: target.to_owned() });
        let mut found = Vec::new();
        // Against one player again and again
        let against: Vec<&VoteStart> = self.votes.iter().filter(|v| same(&v.target, target)).collect();
        if against.len() >= VOTES_REPEATED {
            let mut callers: Vec<(String, usize)> = Vec::new();
            for vote in &against {
                match callers.iter_mut().find(|(name, _)| same(name, &vote.caller)) {
                    Some((_, n)) => *n += 1,
                    None => callers.push((vote.caller.clone(), 1)),
                }
            }
            let count = against.len();
            let names = callers.iter().map(|(name, n)| if *n > 1 { format!("{name} ({n})") } else { name.clone() }).collect::<Vec<_>>().join(", ");
            let acts_on: Vec<Who> = callers.iter().filter(|(_, n)| *n >= VOTES_REPEATED).map(|(name, _)| who(name)).filter(Who::known).collect();
            if self.allow(at, &[(format!("votes:{}", target.to_lowercase()), VOTES_EACH)]) {
                found.push(Noticed {
                    kind: Type::KickVotes,
                    about: Some(who(target)),
                    by: None,
                    title: format!("Repeated kick votes against {target}"),
                    detail: format!(
                        "{count} votes to kick {target} called in 5 minutes, by {} ({names})",
                        if callers.len() == 1 { "one player".to_owned() } else { format!("{} players", callers.len()) }
                    ),
                    acts_on,
                });
            }
        }
        // Two players trading them
        let each_way = |a: &str, b: &str| self.votes.iter().filter(|v| same(&v.caller, a) && same(&v.target, b)).count();
        let (there, back) = (each_way(caller, target), each_way(target, caller));
        if there >= VOTES_EACH_WAY && back >= VOTES_EACH_WAY {
            let mut pair = [caller.to_lowercase(), target.to_lowercase()];
            pair.sort();
            if self.allow(at, &[(format!("feud:{}|{}", pair[0], pair[1]), VOTES_EACH)]) {
                let (a, b) = (who(caller), who(target));
                found.push(Noticed {
                    kind: Type::KickVotes,
                    about: Some(b.clone()),
                    by: Some(a.clone()),
                    title: format!("Kick votes back and forth: {caller} and {target}"),
                    detail: format!("{caller} called {there} votes to kick {target}, and {target} called {back} to kick {caller}, in 5 minutes"),
                    acts_on: [a, b].into_iter().filter(Who::known).collect(),
                });
            }
        }
        found
    }

    /// A kill at `at` (`timed`: the server said when), by engine numbers, `who` naming each as who's on says. Only a
    /// kill of one player by another counts: no suicide, no team kill, nobody missing. A burst (5 in 10 s, of 3
    /// players or more; one a server a minute, one a killer in 5) is a highlight; a rate (12 in 3 s, of 6 or more; one
    /// a killer in 2 minutes) is for review, and only when the server said when. Nothing in a quiet mode (P17).
    pub fn kill(&mut self, at: f64, timed: bool, killer: &str, victim: &str, who: &dyn Fn(&str) -> Option<InGame>) -> Vec<Noticed> {
        if self.is_quiet() || killer.is_empty() || victim.is_empty() || killer == victim {
            return Vec::new();
        }
        let (by, of) = (who(killer), who(victim));
        if let (Some(by), Some(of)) = (&by, &of) {
            if !by.id.is_empty() && by.id == of.id {
                return Vec::new(); // the same player: a suicide
            }
            if by.team.is_some() && by.team == of.team {
                return Vec::new(); // a team kill
            }
        }
        let key = |engine: &str, seen: &Option<InGame>| seen.as_ref().filter(|s| !s.id.is_empty()).map_or_else(|| format!("engine:{engine}"), |s| s.id.clone());
        let (killer_key, victim_key) = (key(killer, &by), key(victim, &of));
        while self.kills.front().is_some_and(|k| at - k.at >= BURST_WINDOW) {
            self.kills.pop_front();
        }
        if self.kills.len() >= KILLS_KEPT {
            self.kills.pop_front();
        }
        self.kills.push_back(KillSeen { at, killer: killer_key.clone(), victim: victim_key });
        let shown = by.as_ref().map(|s| Who { id: s.id.clone(), name: if s.name.is_empty() { format!("engine number {killer}") } else { s.name.clone() } }).unwrap_or_else(|| Who::named(&format!("engine number {killer}")));
        let name = shown.name.clone();
        let theirs = |kills: &VecDeque<KillSeen>, window: f64| -> (usize, usize) {
            let kills: Vec<&KillSeen> = kills.iter().filter(|k| k.killer == killer_key && at - k.at < window).collect();
            let victims: HashSet<&str> = kills.iter().map(|k| k.victim.as_str()).collect();
            (kills.len(), victims.len())
        };
        let mut found = Vec::new();
        let (count, victims) = theirs(&self.kills, BURST_WINDOW);
        if count >= BURST_KILLS && victims >= BURST_VICTIMS && !self.last_burst.is_some_and(|last| at - last < BURST_EACH_SERVER) && self.allow(at, &[(format!("burst:{killer_key}"), BURST_EACH_KILLER)]) {
            self.last_burst = Some(at);
            found.push(Noticed {
                kind: Type::KillBurst,
                about: Some(shown.clone()),
                by: None,
                title: format!("{name}: {count} kills in 10 seconds"),
                detail: format!("{count} kills of {victims} players within 10 seconds: a highlight, not proof of anything"),
                acts_on: [shown.clone()].into_iter().filter(Who::known).collect(),
            });
        }
        let (count, victims) = theirs(&self.kills, RATE_WINDOW);
        if timed && count >= RATE_KILLS && victims >= RATE_VICTIMS && self.allow(at, &[(format!("rate:{killer_key}"), RATE_EACH_KILLER)]) {
            found.push(Noticed {
                kind: Type::KillRate,
                about: Some(shown.clone()),
                by: None,
                title: format!("Unusual kill rate: {name}"),
                detail: format!(
                    "{count} kills of {victims} players within 3 seconds. It can be innocent: explosives, a game type of its own, or the kill feed arriving late"
                ),
                acts_on: [shown].into_iter().filter(Who::known).collect(),
            });
        }
        found
    }

    /// The server's anti-cheat reported `who` at `at`, saying `what` (empty: nothing more): once a minute a player.
    pub fn cheat(&mut self, at: f64, who: Who, what: &str) -> Option<Noticed> {
        let key = if who.known() { who.id.clone() } else { who.name.to_lowercase() };
        if key.is_empty() || !self.allow(at, &[(format!("cheat:{key}"), CHEAT_EACH_PLAYER)]) {
            return None;
        }
        let name = if who.name.is_empty() { "a player".to_owned() } else { who.name.clone() };
        let what = what.trim();
        Some(Noticed {
            kind: Type::AntiCheat,
            about: Some(who.clone()),
            by: None,
            title: format!("The server's anti-cheat reported {name}"),
            detail: if what.is_empty() { "The server said nothing more. Look into it before acting.".to_owned() } else { format!("The server said: {what}. Look into it before acting.") },
            acts_on: [who].into_iter().filter(Who::known).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> Who {
        Who { id: format!("id-{}", name.to_lowercase()), name: name.to_owned() }
    }

    fn players(engine: &str) -> Option<InGame> {
        let n: u32 = engine.parse().ok()?;
        Some(InGame { id: format!("p{n}"), name: format!("P{n}"), team: None })
    }

    #[test]
    fn kick_votes_repeated_against_one_player_and_traded_by_two_are_found_and_held_back() {
        let mut lane = Lane::new();
        // A -> B, B -> A, A -> B, B -> A, 10 s apart: the fourth is back and forth
        assert!(lane.kick_vote(0.0, "Alice", "Bravo", &by_name).is_empty());
        assert!(lane.kick_vote(10.0, "Bravo", "Alice", &by_name).is_empty());
        assert!(lane.kick_vote(20.0, "Alice", "Bravo", &by_name).is_empty());
        let found = lane.kick_vote(30.0, "Bravo", "Alice", &by_name);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Kick votes back and forth: Bravo and Alice");
        assert_eq!(found[0].acts_on.len(), 2, "both callers, each repeating kick votes");
        // Charlie -> Bravo: three against Bravo now (Alice twice, Charlie once): repeated, acting on nobody (no caller
        // called three)
        let found = lane.kick_vote(40.0, "Charlie", "Bravo", &by_name);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Repeated kick votes against Bravo");
        assert!(found[0].detail.contains("3 votes") && found[0].detail.contains("Alice (2), Charlie"), "{}", found[0].detail);
        assert!(found[0].acts_on.is_empty(), "the one voted against is never acted on, nor a caller of one");
        assert_eq!(found[0].about.as_ref().map(|w| w.name.as_str()), Some("Bravo"));
        // Another within 2 minutes: held back
        assert!(lane.kick_vote(50.0, "Charlie", "Bravo", &by_name).is_empty());
    }

    #[test]
    fn one_caller_repeating_votes_is_acted_on_and_the_window_is_five_minutes() {
        let mut lane = Lane::new();
        lane.kick_vote(0.0, "Alice", "Zed", &by_name);
        lane.kick_vote(100.0, "Alice", "Zed", &by_name);
        let found = lane.kick_vote(200.0, "alice", "zed", &by_name);
        assert_eq!(found.len(), 1, "names compared in any case");
        assert_eq!(found[0].acts_on.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["id-alice"]);
        // Past 5 minutes the first ones are gone
        let mut lane = Lane::new();
        lane.kick_vote(0.0, "Alice", "Zed", &by_name);
        lane.kick_vote(100.0, "Bravo", "Zed", &by_name);
        assert!(lane.kick_vote(400.0, "Charlie", "Zed", &by_name).is_empty());
        // The server's own vote, or a name two players share (`who` can't tell them apart), is never acted on
        let mut lane = Lane::new();
        assert!(lane.kick_vote(0.0, "the server", "Zed", &by_name).is_empty());
        let nobody = |name: &str| Who::named(name);
        lane.kick_vote(1.0, "Alice", "Zed", &nobody);
        lane.kick_vote(2.0, "Alice", "Zed", &nobody);
        let found = lane.kick_vote(3.0, "Alice", "Zed", &nobody);
        assert!(found[0].acts_on.is_empty());
    }

    #[test]
    fn a_burst_is_a_highlight_and_a_rate_past_anyone_is_for_review() {
        let mut lane = Lane::new();
        lane.play("guardian", "Slayer", "Big Team");
        // 5 kills in 10 s, of 3 players: a burst
        let mut found = Vec::new();
        for (i, victim) in ["2", "3", "4", "2", "3"].iter().enumerate() {
            found.extend(lane.kill(100.0 + i as f64 * 2.0, true, "1", victim, &players));
        }
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].kind, found[0].title.as_str()), (Type::KillBurst, "P1: 5 kills in 10 seconds"));
        assert!(!found[0].kind.review());
        // 12 kills of 6 players in 3 s (whole seconds: 100, 101, 102): a rate, for review
        let mut lane = Lane::new();
        let mut found = Vec::new();
        for i in 0..12u32 {
            found.extend(lane.kill(100.0 + f64::from(i / 4), true, "1", &(2 + i % 6).to_string(), &players));
        }
        let rate: Vec<&Noticed> = found.iter().filter(|f| f.kind == Type::KillRate).collect();
        assert_eq!(rate.len(), 1);
        assert_eq!(rate[0].acts_on, vec![Who { id: "p1".into(), name: "P1".into() }]);
        // The same without the server's time: no rate
        let mut lane = Lane::new();
        let found: Vec<Noticed> = (0..12u32).flat_map(|i| lane.kill(100.0, false, "1", &(2 + i % 6).to_string(), &players)).collect();
        assert!(found.iter().all(|f| f.kind != Type::KillRate));
        // Spread over 4 whole seconds (100 to 103): not within 3
        let mut lane = Lane::new();
        let found: Vec<Noticed> = (0..12u32).flat_map(|i| lane.kill(100.0 + f64::from(i / 3), true, "1", &(2 + i % 6).to_string(), &players)).collect();
        assert!(found.iter().all(|f| f.kind != Type::KillRate));
    }

    #[test]
    fn a_suicide_a_team_kill_and_a_kill_with_nobody_are_never_counted() {
        let teams = |engine: &str| -> Option<InGame> {
            let n: u32 = engine.parse().ok()?;
            Some(InGame { id: format!("p{n}"), name: format!("P{n}"), team: Some(if n < 10 { "red" } else { "blue" }.to_owned()) })
        };
        let mut lane = Lane::new();
        for i in 0..10u32 {
            assert!(lane.kill(100.0 + f64::from(i), true, "1", &(2 + i % 5).to_string(), &teams).is_empty(), "team kills");
            assert!(lane.kill(100.0, true, "1", "1", &teams).is_empty());
            assert!(lane.kill(100.0, true, "", "2", &teams).is_empty());
        }
        assert_eq!(lane.kills.len(), 0);
        // Red on blue counts
        let found: Vec<Noticed> = (0..5u32).flat_map(|i| lane.kill(200.0 + f64::from(i), true, "1", &(10 + i % 3).to_string(), &teams)).collect();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn kills_are_quiet_in_infection_and_swat_style_modes_and_a_new_game_starts_the_count_again() {
        assert!(quiet("Infection", ""));
        assert!(quiet("Slayer", "LZ · SWAT Snipers"));
        assert!(quiet("fat_kid", "") && quiet("Fat-Kid", "") && quiet("FatKid", "") && quiet("", "fat kid fridays"));
        assert!(!quiet("Slayer", "Swatter's Den") && !quiet("Team Slayer", "Big Team"), "whole words only");
        let mut lane = Lane::new();
        assert!(lane.play("guardian", "Infection", "Alpha"));
        let found: Vec<Noticed> = (0..20u32).flat_map(|i| lane.kill(100.0, true, "1", &(2 + i % 6).to_string(), &players)).collect();
        assert!(found.is_empty(), "quiet");
        // Four kills, then a new game: the count starts again
        lane.play("guardian", "Slayer", "Alpha");
        for i in 0..4u32 {
            lane.kill(200.0 + f64::from(i), true, "1", &(2 + i).to_string(), &players);
        }
        lane.play("valhalla", "Slayer", "Alpha");
        assert!(lane.kill(205.0, true, "1", "9", &players).is_empty(), "the four before the change don't count");
    }

    #[test]
    fn the_anti_cheat_is_once_a_minute_a_player_and_a_reset_keeps_what_s_held_back() {
        let mut lane = Lane::new();
        let zed = Who { id: "zz".into(), name: "Zed".into() };
        let found = lane.cheat(10.0, zed.clone(), "aim snapped").unwrap();
        assert_eq!(found.title, "The server's anti-cheat reported Zed");
        assert!(found.detail.contains("aim snapped") && found.detail.contains("Look into it"));
        assert_eq!(found.acts_on, vec![zed.clone()]);
        lane.reset();
        assert!(lane.cheat(40.0, zed.clone(), "").is_none(), "held back through a reset");
        assert!(lane.cheat(71.0, zed, "").is_some());
        assert!(lane.cheat(80.0, Who::named(""), "").is_none(), "nobody to report");
    }
}
