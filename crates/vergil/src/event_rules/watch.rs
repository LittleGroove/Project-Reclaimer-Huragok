//! What each server's event rules watch (stage 2): its facts, kept from what Vergil hears, and the moments a trigger
//! can answer, worked out as each thing comes. Pure: nothing here reads a clock, the database or a console.
//! Behaviour from ONI RCON's spec, `design/oni-rcon/07` §2-3, with its bugs fixed (P21, OQ17: a kill seen after a game
//! was joined midway is never its first).

use std::collections::HashMap;

use super::blocks::Trigger;

/// A player a moment is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    /// Their player ID ('' when the console didn't say).
    pub id: String,
    /// Their name.
    pub name: String,
}

impl Who {
    /// Someone by ID and name.
    pub fn new(id: &str, name: &str) -> Who {
        Who { id: id.to_owned(), name: name.to_owned() }
    }
}

/// Something heard about a server, as the watch takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// A medal, from the service's live medals or a game's report.
    Medal {
        /// Who earned it.
        player: Who,
        /// As the game names it.
        medal: String,
    },
    /// A kill, its killer and victim found by their engine numbers.
    Kill {
        /// Who killed (none: nobody, or not known).
        killer: Option<Who>,
        /// Who died.
        victim: Who,
        /// Killer and victim on one team.
        team_kill: bool,
    },
    /// The server's own count of a player's kills this game (`players`' `kills`): a game joined midway starts there.
    Tally {
        /// Their player ID.
        id: String,
        /// Their kills.
        kills: u32,
    },
    /// A player joined (with the name they have).
    Join(Who),
    /// A player left.
    Leave(Who),
    /// A vote was called.
    Vote {
        /// Who called it.
        caller: Who,
        /// Its subject's first word, in lower case (`kick`).
        subject: String,
        /// The rest of the subject (whom it's against, for a kick).
        target: String,
    },
    /// A `phase` event or reading (`no_game`, `playing`, `finished`).
    Phase(String),
    /// A `server_phase` event or reading (`lobby`, `voting`, `countdown`, `loading`, `in_game`, `post_game`).
    ServerPhase(String),
    /// How many are on now, and the slots when known.
    Count {
        /// On now.
        players: u32,
        /// Slots (`max_players`).
        slots: Option<u32>,
    },
    /// A frame-rate reading.
    FrameRate(u32),
    /// Each team's score, as `players` or `status` gives them (`team_scores`, R6: empty in a free-for-all).
    Scores(Vec<(String, i64)>),
}

/// A moment a trigger can answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A medal earned.
    Medal {
        /// Who.
        player: Who,
        /// Which.
        medal: String,
    },
    /// The first kill of a game seen from its start.
    FirstKill {
        /// The killer.
        player: Who,
        /// Who they killed.
        victim: Who,
    },
    /// A kill, with the killer's kills this game now.
    Kills {
        /// The killer.
        player: Who,
        /// Who they killed.
        victim: Who,
        /// Their kills this game.
        kills: u32,
    },
    /// A teammate killed.
    Betrayal {
        /// The killer.
        player: Who,
        /// Their teammate.
        victim: Who,
    },
    /// A reading after another (or the first).
    FrameRate {
        /// The reading before, if any.
        before: Option<u32>,
        /// This one.
        now: u32,
    },
    /// A join.
    Join(Who),
    /// A leave.
    Leave(Who),
    /// A vote called: the player is its caller (P21).
    Vote {
        /// Who called it.
        caller: Who,
        /// Its subject's first word.
        subject: String,
        /// Whom it's against.
        target: String,
    },
    /// A game started.
    GameStart,
    /// A game ended, seen playing.
    GameEnd,
    /// A playlist's ballot opened.
    Ballot,
    /// The count changed from one known count to another.
    Count {
        /// Before.
        before: u32,
        /// Now.
        now: u32,
        /// The slots, when known.
        slots: Option<u32>,
    },
    /// A player's chat line caught by some rules' words: each rule caught, and what caught it.
    Chat {
        /// Who said it.
        player: Who,
        /// Its channel (`global`, `team`…).
        channel: String,
        /// Each rule whose words caught it, and the words that did.
        hits: Vec<(i64, String)>,
    },
    /// A player died: not by their own hand or the world's (that's a [`Moment::Suicide`]).
    Death {
        /// Who died: the player.
        victim: Who,
        /// Who killed them, if known.
        killer: Option<Who>,
    },
    /// A player died by their own hand or the world's.
    Suicide {
        /// Who.
        player: Who,
    },
    /// A player's team changed.
    TeamChanged {
        /// Who.
        player: Who,
        /// Their team before.
        from: String,
        /// Their team now.
        to: String,
    },
    /// A player's first time on any of the servers.
    FirstJoin(Who),
    /// A player back after a while away.
    BackAfter {
        /// Who.
        player: Who,
        /// Whole days away.
        days: u64,
    },
    /// A player joined under a name they've never been seen under.
    NewName(Who),
    /// A player has been on this long this visit.
    OnFor {
        /// Who.
        player: Who,
        /// Minutes on.
        minutes: u32,
    },
    /// A player given a rank.
    RankGiven {
        /// Who.
        player: Who,
        /// The rank.
        rank: crate::rank::Rank,
    },
    /// A player's rank taken.
    RankTaken {
        /// Who.
        player: Who,
        /// The rank they had.
        was: crate::rank::Rank,
    },
    /// A player linked their Discord.
    Linked(Who),
    /// The anti-cheat reported a player.
    Cheat {
        /// Who.
        player: Who,
        /// What it said.
        detail: String,
    },
    /// The Superintendent started the server.
    ServerStarted,
    /// The Superintendent restarted it on purpose.
    ServerRestarted,
    /// An update waits for the game's end there.
    UpdateWaiting,
    /// A rules' counter moved, by a count step.
    Counter {
        /// Its name.
        name: String,
        /// Its value before.
        before: i64,
        /// Its value now.
        now: i64,
        /// Whose it is, for a player's.
        player: Option<Who>,
    },
    /// A player's vote call held at the vote gate (R10): its caller and target by player ID.
    VoteGate {
        /// Who called it.
        caller: Who,
        /// Its kind (`kick`).
        kind: String,
        /// Whom it's against, for a kick vote.
        target: Option<Who>,
        /// The call's number, for `votegate <call> allow|deny`.
        call: u64,
    },
    /// A players' vote ended (R4).
    VoteEnded {
        /// Who called it (nobody's ID for one the console called: "the server").
        caller: Who,
        /// Its subject's first word.
        subject: String,
        /// The rest of the subject (whom a kick vote was against).
        target: String,
        /// How it ended.
        state: super::play::VoteEnd,
    },
    /// The server turned a player away as they joined.
    Refused {
        /// Who (by ID; their name when the server or Huragok's records give it).
        player: Who,
        /// Why, as the server said it.
        reason: String,
    },
    /// A team's score moved past a point: from `before` to `now`.
    TeamScore {
        /// The team, as the server names it (`Red`).
        team: String,
        /// Its score at the reading before.
        before: i64,
        /// Its score now.
        now: i64,
    },
    /// A poll was decided (R5): the answer that won, if any did.
    PollDecided {
        /// Its question.
        question: String,
        /// The answer that won (none: no answer won).
        winner: Option<String>,
    },
    /// A `reclaimer-bot` joined the server's chat (never a player).
    BotJoin {
        /// The bot, by its ID and name.
        bot: Who,
    },
    /// A bot left.
    BotLeave {
        /// The bot.
        bot: Who,
        /// The event's `reason` (`kick`, `ban`, the words about its role), none when it left by itself or went quiet.
        reason: Option<String>,
    },
    /// A player pressed a panel's button (fields assumed: [`Trigger::PanelPress`]).
    PanelPress {
        /// Who pressed it.
        player: Who,
        /// The panel's id.
        panel: String,
        /// The button's label (or `button <n>` when only its place came and Huragok doesn't know its label).
        button: String,
    },
}

impl Moment {
    /// The player it's about, if any.
    pub fn player(&self) -> Option<&Who> {
        match self {
            Moment::Medal { player, .. } | Moment::FirstKill { player, .. } | Moment::Kills { player, .. } | Moment::Betrayal { player, .. } => Some(player),
            Moment::Join(player) | Moment::Leave(player) => Some(player),
            Moment::Vote { caller, .. } => Some(caller),
            Moment::Chat { player, .. }
            | Moment::Suicide { player }
            | Moment::TeamChanged { player, .. }
            | Moment::BackAfter { player, .. }
            | Moment::OnFor { player, .. }
            | Moment::RankGiven { player, .. }
            | Moment::RankTaken { player, .. }
            | Moment::Cheat { player, .. } => Some(player),
            Moment::Death { victim, .. } => Some(victim),
            Moment::FirstJoin(player) | Moment::NewName(player) | Moment::Linked(player) => Some(player),
            Moment::Counter { player, .. } => player.as_ref(),
            Moment::VoteGate { caller, .. } | Moment::VoteEnded { caller, .. } => Some(caller),
            Moment::Refused { player, .. } | Moment::PanelPress { player, .. } => Some(player),
            _ => None,
        }
    }
}

impl Trigger {
    /// Whether a moment is this trigger's. The time-kept ones (`down`, `back`, `every`, `at`) never are: they come
    /// from [`super::timers`].
    pub fn answers(&self, moment: &Moment) -> bool {
        match (self, moment) {
            (Trigger::Medal { medals }, Moment::Medal { medal, .. }) => medals.is_empty() || medals.iter().any(|m| m.eq_ignore_ascii_case(medal)),
            (Trigger::FirstKill, Moment::FirstKill { .. }) => true,
            (Trigger::KillsReached { kills: n }, Moment::Kills { kills, .. }) => kills == n,
            (Trigger::Betrayal, Moment::Betrayal { .. }) => true,
            (Trigger::FrameRateUnder { fps }, Moment::FrameRate { before, now }) => now < fps && before.is_none_or(|b| b >= *fps),
            (Trigger::FrameRateBack { fps }, Moment::FrameRate { before, now }) => now >= fps && before.is_some_and(|b| b < *fps),
            (Trigger::Join, Moment::Join(_)) | (Trigger::Leave, Moment::Leave(_)) => true,
            (Trigger::Vote { subject: want }, Moment::Vote { subject, .. }) => want.as_ref().is_none_or(|w| w == subject),
            (Trigger::GameStart, Moment::GameStart) | (Trigger::GameEnd, Moment::GameEnd) | (Trigger::Ballot, Moment::Ballot) => true,
            (Trigger::Full, Moment::Count { before, now, slots }) => slots.is_some_and(|s| s > 0 && now >= &s && before < &s),
            (Trigger::Empty, Moment::Count { before, now, .. }) => *now == 0 && *before > 0,
            (Trigger::PlayersUpTo { players: n }, Moment::Count { before, now, .. }) => before < n && now >= n,
            (Trigger::PlayersUnder { players: n }, Moment::Count { before, now, .. }) => before >= n && now < n,
            (Trigger::Death, Moment::Death { .. } | Moment::Suicide { .. }) | (Trigger::Suicide, Moment::Suicide { .. }) => true,
            (Trigger::TeamChanged, Moment::TeamChanged { .. }) | (Trigger::FirstJoin, Moment::FirstJoin(_)) | (Trigger::NewName, Moment::NewName(_)) => true,
            (Trigger::BackAfter { days: want }, Moment::BackAfter { days, .. }) => *days >= u64::from(*want),
            (Trigger::OnFor { minutes: want }, Moment::OnFor { minutes, .. }) => minutes == want,
            (Trigger::RankGiven { rank: want }, Moment::RankGiven { rank, .. }) => want.is_none_or(|w| w == *rank),
            (Trigger::RankTaken, Moment::RankTaken { .. }) | (Trigger::Linked, Moment::Linked(_)) | (Trigger::Cheat, Moment::Cheat { .. }) => true,
            (Trigger::ServerStarted, Moment::ServerStarted) | (Trigger::ServerRestarted, Moment::ServerRestarted) | (Trigger::UpdateWaiting, Moment::UpdateWaiting) => true,
            (Trigger::Counter { counter, value }, Moment::Counter { name, before, now, .. }) => {
                counter.name == *name && ((before < value && now >= value) || (before > value && now <= value))
            }
            (Trigger::VoteGate { subject: want }, Moment::VoteGate { kind, .. }) => want.as_ref().is_none_or(|w| w == kind),
            (Trigger::VoteEnded { state: want, subject: wanted }, Moment::VoteEnded { state, subject, .. }) => {
                want.is_none_or(|w| w == *state) && wanted.as_ref().is_none_or(|w| w == subject)
            }
            (Trigger::Refused, Moment::Refused { .. }) => true,
            (Trigger::TeamScore { score }, Moment::TeamScore { before, now, .. }) => *before < i64::from(*score) && *now >= i64::from(*score),
            (Trigger::PollAnswered { answer }, Moment::PollDecided { winner, .. }) => {
                answer.as_ref().is_none_or(|a| winner.as_ref().is_some_and(|w| w.trim().eq_ignore_ascii_case(a)))
            }
            (Trigger::BotJoin { name }, Moment::BotJoin { bot }) | (Trigger::BotLeave { name }, Moment::BotLeave { bot, .. }) => {
                name.as_ref().is_none_or(|n| n.eq_ignore_ascii_case(bot.name.trim()))
            }
            (Trigger::PanelPress { panel: want, button: wanted }, Moment::PanelPress { panel, button, .. }) => {
                want.as_ref().is_none_or(|w| w.eq_ignore_ascii_case(panel.trim())) && wanted.as_ref().is_none_or(|w| w.eq_ignore_ascii_case(button.trim()))
            }
            // A chat trigger answers only for the rules its words caught: [`super::fired`] reads the hits
            _ => false,
        }
    }
}

/// One server's facts, as its rules see them. Forgotten when its console's link drops (a new link starts afresh:
/// the first phase seen on it never fires anything).
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// How many are on, once known.
    pub count: Option<u32>,
    /// Its slots, once known.
    pub slots: Option<u32>,
    /// Its latest frame rate.
    pub fps: Option<u32>,
    /// Its `phase`, as last heard on this link.
    pub phase: Option<String>,
    /// Its `server_phase`, as last heard on this link.
    pub server_phase: Option<String>,
    /// Each team's score, as last read on this link (empty: a free-for-all; none: not read yet).
    pub scores: Option<Vec<(String, i64)>>,
    /// This game was seen from its start.
    from_start: bool,
    /// Its first kill came already.
    first_kill: bool,
    /// Kills this game, by player ID.
    kills: HashMap<String, u32>,
}

impl Watch {
    /// A server just seen (its console signed in again: everything but its frame rate starts afresh).
    pub fn new() -> Watch {
        Watch::default()
    }

    /// The link dropped: what only the link knew goes.
    pub fn link_dropped(&mut self) {
        *self = Watch { fps: self.fps, slots: self.slots, ..Watch::default() };
    }

    /// A player's kills this game, as counted.
    pub fn kills_of(&self, id: &str) -> Option<u32> {
        self.kills.get(id).copied()
    }

    /// One thing heard: the moments it makes, in order.
    pub fn hear(&mut self, heard: Heard) -> Vec<Moment> {
        match heard {
            Heard::Medal { player, medal } => vec![Moment::Medal { player, medal }],
            Heard::Kill { killer, victim, team_kill } => {
                let nobody = victim.id.is_empty() && victim.name.is_empty();
                let Some(killer) = killer.filter(|k| !(k.id.is_empty() && k.name.is_empty())) else {
                    // The world killed them (a fall): a suicide, as the game counts it
                    return if nobody { Vec::new() } else { vec![Moment::Suicide { player: victim }] };
                };
                if killer == victim || (!killer.id.is_empty() && killer.id == victim.id) {
                    return vec![Moment::Suicide { player: victim }]; // a suicide earns nothing else
                }
                let death = (!nobody).then(|| Moment::Death { victim: victim.clone(), killer: Some(killer.clone()) });
                if team_kill {
                    return std::iter::once(Moment::Betrayal { player: killer, victim }).chain(death).collect();
                }
                let mut out: Vec<Moment> = death.into_iter().collect();
                if self.from_start && !self.first_kill {
                    out.push(Moment::FirstKill { player: killer.clone(), victim: victim.clone() });
                }
                self.first_kill = true;
                let kills = if killer.id.is_empty() {
                    None
                } else {
                    let count = self.kills.entry(killer.id.clone()).or_insert(0);
                    *count += 1;
                    Some(*count)
                };
                if let Some(kills) = kills {
                    out.push(Moment::Kills { player: killer, victim, kills });
                }
                out
            }
            Heard::Tally { id, kills } => {
                // The server's count is the truth; a kill heard since it was read is in it already
                let count = self.kills.entry(id).or_insert(0);
                *count = (*count).max(kills);
                Vec::new()
            }
            Heard::Join(who) => vec![Moment::Join(who)],
            Heard::Leave(who) => vec![Moment::Leave(who)],
            Heard::Vote { caller, subject, target } => vec![Moment::Vote { caller, subject, target }],
            Heard::Phase(phase) => {
                let before = self.phase.replace(phase.clone());
                match (before.as_deref(), phase.as_str()) {
                    (None, "playing") => {
                        // Joined midway: the game counts, its first kill doesn't (OQ17)
                        self.first_kill = true;
                        Vec::new()
                    }
                    (Some(before), "playing") if before != "playing" => {
                        self.from_start = true;
                        self.first_kill = false;
                        self.kills.clear();
                        vec![Moment::GameStart]
                    }
                    (Some("playing"), "finished") => {
                        self.from_start = false;
                        vec![Moment::GameEnd]
                    }
                    _ => Vec::new(),
                }
            }
            Heard::ServerPhase(phase) => {
                let before = self.server_phase.replace(phase.clone());
                match before {
                    Some(before) if before != "voting" && phase == "voting" => vec![Moment::Ballot],
                    _ => Vec::new(),
                }
            }
            Heard::Count { players, slots } => {
                if slots.is_some() {
                    self.slots = slots;
                }
                let before = self.count.replace(players);
                match before {
                    Some(before) if before != players => vec![Moment::Count { before, now: players, slots: self.slots }],
                    _ => Vec::new(),
                }
            }
            Heard::FrameRate(now) => {
                let before = self.fps.replace(now);
                vec![Moment::FrameRate { before, now }]
            }
            Heard::Scores(now) => {
                // The first reading on a link only knows them; a team new since starts from nothing
                let before = self.scores.replace(now.clone());
                let Some(before) = before else { return Vec::new() };
                now.into_iter()
                    .filter_map(|(team, score)| {
                        let was = before.iter().find(|(t, _)| t.eq_ignore_ascii_case(&team)).map_or(0, |(_, s)| *s);
                        (score > was).then_some(Moment::TeamScore { team, before: was, now: score })
                    })
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(n: u32) -> Who {
        Who::new(&format!("{n:064x}"), &format!("P{n}"))
    }

    fn kill(a: u32, b: u32) -> Heard {
        Heard::Kill { killer: Some(who(a)), victim: who(b), team_kill: false }
    }

    #[test]
    fn a_game_seen_from_its_start_has_a_first_kill_and_kills_counted_from_nothing() {
        let mut w = Watch::new();
        assert!(w.hear(Heard::Phase("no_game".into())).is_empty(), "the first phase on a link says nothing");
        assert_eq!(w.hear(Heard::Phase("playing".into())), [Moment::GameStart]);
        let died = |victim, killer| Moment::Death { victim: who(victim), killer: Some(who(killer)) };
        assert_eq!(w.hear(kill(1, 2)), [died(2, 1), Moment::FirstKill { player: who(1), victim: who(2) }, Moment::Kills { player: who(1), victim: who(2), kills: 1 }]);
        assert_eq!(w.hear(kill(1, 3)), [died(3, 1), Moment::Kills { player: who(1), victim: who(3), kills: 2 }], "the first only once");
        assert_eq!(w.hear(Heard::Kill { killer: Some(who(2)), victim: who(2), team_kill: false }), [Moment::Suicide { player: who(2) }], "a suicide earns nothing else");
        assert_eq!(w.hear(Heard::Kill { killer: None, victim: who(2), team_kill: false }), [Moment::Suicide { player: who(2) }], "the world killed them");
        assert_eq!(w.hear(Heard::Kill { killer: Some(who(3)), victim: who(4), team_kill: true }), [Moment::Betrayal { player: who(3), victim: who(4) }, died(4, 3)]);
        assert_eq!(w.kills_of(&who(3).id), None, "a betrayal counts toward nothing");
        assert_eq!(w.hear(Heard::Phase("finished".into())), [Moment::GameEnd]);
        assert_eq!(w.hear(Heard::Phase("no_game".into())), []);
        assert_eq!(w.hear(Heard::Phase("playing".into())), [Moment::GameStart]);
        assert_eq!(w.kills_of(&who(1).id), None, "a new game starts everyone afresh");
    }

    #[test]
    fn a_game_joined_midway_has_no_first_kill_and_takes_the_servers_own_count() {
        let mut w = Watch::new();
        assert!(w.hear(Heard::Phase("playing".into())).is_empty(), "no start seen");
        w.hear(Heard::Tally { id: who(1).id, kills: 9 });
        assert_eq!(w.hear(kill(1, 2))[1..], [Moment::Kills { player: who(1), victim: who(2), kills: 10 }], "never a first kill (OQ17)");
        w.hear(Heard::Tally { id: who(1).id, kills: 10 });
        assert_eq!(w.kills_of(&who(1).id), Some(10), "a kill heard since the count was read isn't counted twice");
        assert_eq!(w.hear(Heard::Phase("finished".into())), [Moment::GameEnd], "its end is still an end");
    }

    #[test]
    fn counts_cross_and_a_lost_link_forgets_the_game() {
        let mut w = Watch::new();
        assert!(w.hear(Heard::Count { players: 3, slots: Some(4) }).is_empty(), "the first count is only known");
        assert_eq!(w.hear(Heard::Count { players: 4, slots: None }), [Moment::Count { before: 3, now: 4, slots: Some(4) }]);
        assert!(w.hear(Heard::Count { players: 4, slots: None }).is_empty(), "no change, no moment");
        w.hear(Heard::Phase("no_game".into()));
        w.hear(Heard::FrameRate(60));
        w.link_dropped();
        assert_eq!((w.count, w.phase.clone(), w.fps, w.slots), (None, None, Some(60), Some(4)));
        assert!(w.hear(Heard::Phase("playing".into())).is_empty(), "a new link's first phase says nothing");
        assert_eq!(w.hear(Heard::ServerPhase("in_game".into())), []);
        assert_eq!(w.hear(Heard::ServerPhase("voting".into())), [Moment::Ballot]);
        assert_eq!(w.hear(Heard::ServerPhase("voting".into())), [], "once a gap");
    }

    #[test]
    fn each_trigger_answers_its_own_moments() {
        let count = |before, now, slots| Moment::Count { before, now, slots };
        assert!(Trigger::Full.answers(&count(7, 8, Some(8))) && !Trigger::Full.answers(&count(8, 8, Some(8))) && !Trigger::Full.answers(&count(7, 8, None)));
        assert!(Trigger::Empty.answers(&count(1, 0, None)) && !Trigger::Empty.answers(&count(2, 1, None)));
        assert!(Trigger::PlayersUpTo { players: 8 }.answers(&count(6, 9, None)) && !Trigger::PlayersUpTo { players: 8 }.answers(&count(8, 9, None)));
        assert!(Trigger::PlayersUnder { players: 4 }.answers(&count(4, 3, None)) && !Trigger::PlayersUnder { players: 4 }.answers(&count(3, 2, None)));
        let fps = |before, now| Moment::FrameRate { before, now };
        let under = Trigger::FrameRateUnder { fps: 40 };
        assert!(under.answers(&fps(None, 30)) && under.answers(&fps(Some(55), 39)) && !under.answers(&fps(Some(35), 30)));
        let back = Trigger::FrameRateBack { fps: 54 };
        assert!(back.answers(&fps(Some(40), 54)) && !back.answers(&fps(None, 60)) && !back.answers(&fps(Some(55), 60)));
        let medal = |m: &str| Moment::Medal { player: who(1), medal: m.into() };
        assert!(Trigger::Medal { medals: vec![] }.answers(&medal("Killjoy")));
        assert!(Trigger::Medal { medals: vec!["Double Kill".into()] }.answers(&medal("double kill")));
        assert!(!Trigger::Medal { medals: vec!["Overkill".into()] }.answers(&medal("Double Kill")));
        let vote = Moment::Vote { caller: who(1), subject: "kick".into(), target: "P2".into() };
        assert!(Trigger::Vote { subject: None }.answers(&vote) && Trigger::Vote { subject: Some("kick".into()) }.answers(&vote));
        assert!(!Trigger::Vote { subject: Some("shuffle".into()) }.answers(&vote));
        assert_eq!(vote.player(), Some(&who(1)), "the player of a vote is its caller (P21)");
        assert!(Trigger::KillsReached { kills: 2 }.answers(&Moment::Kills { player: who(1), victim: who(2), kills: 2 }));
        assert!(!Trigger::KillsReached { kills: 2 }.answers(&Moment::Kills { player: who(1), victim: who(2), kills: 3 }));
        assert!(!Trigger::Every { minutes: 1 }.answers(&Moment::GameStart), "a timer never answers a moment");
    }

    #[test]
    fn a_bots_trigger_and_a_panels_press_answer_their_own_moments() {
        let dj = Moment::BotJoin { bot: Who::new(&who(1).id, "DJ1") };
        assert!(Trigger::BotJoin { name: None }.answers(&dj) && Trigger::BotJoin { name: Some("dj1".into()) }.answers(&dj));
        assert!(!Trigger::BotJoin { name: Some("DJ2".into()) }.answers(&dj) && !Trigger::BotLeave { name: None }.answers(&dj));
        assert_eq!(dj.player(), None, "a bot isn't a player");
        let left = Moment::BotLeave { bot: Who::new(&who(1).id, "DJ1"), reason: None };
        assert!(Trigger::BotLeave { name: Some("DJ1".into()) }.answers(&left) && left.player().is_none());
        let press = Moment::PanelPress { player: who(2), panel: "news".into(), button: "Yes".into() };
        assert_eq!(press.player(), Some(&who(2)), "the presser is the player");
        assert!(Trigger::PanelPress { panel: None, button: None }.answers(&press));
        assert!(Trigger::PanelPress { panel: Some("NEWS".into()), button: Some("yes".into()) }.answers(&press));
        assert!(!Trigger::PanelPress { panel: Some("news".into()), button: Some("No".into()) }.answers(&press));
        assert!(!Trigger::PanelPress { panel: Some("vote".into()), button: None }.answers(&press));
    }
}
