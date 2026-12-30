//! The templates a rule starts from (stage 6; decided 3 December 2026: more than eight, a real library, every one
//! in Huragok's own words). Each is a whole rule, checked like any other, on every server: an editor opens it as a
//! starting point, to change before or after it's saved. A template that posts to Discord takes the channel picked
//! (any channel the bot can post in, as decided); without one, its posts wait for one to be picked.
//!
//! ONI RCON had 63; these are Huragok's own, across the triggers. The next round's (`design/event-rules-next.md`) may
//! kick (`name-guard`), answer the vote gate (`kick-vote-wars-gate`) or change live settings (`full-server-name`,
//! `late-night-weights`: D28 is lifted for rules alone), and each such one starts off; none bans (rules never do).
//!
//! **Each carries its own start** (picked 22 December 2026: 19 on, 9 off), and the
//! pickers say which; its line says what it does once on. One that reads the teams' sizes (`teams_uneven`) starts off
//! whatever it says, for the host to set its gap and turn on (decided 4 December 2026: it never runs
//! by itself until it's turned on), and the database's writer keeps it so.

use super::blocks::{Condition, Day, Place, Step, Trigger, Where};
use super::parts::{Change, Counter, CounterOf, Reset, Someone, Span, Whom};
use super::{EventRule, Scope};
use crate::rank::Rank;

/// One template.
#[derive(Clone, Copy, Debug)]
pub struct Template {
    /// Its key, as `huragok event-rules add --template` names it.
    pub key: &'static str,
    /// Its name, which the rule takes.
    pub name: &'static str,
    /// What it's for, in a line: what it does once on.
    pub about: &'static str,
    /// Whether it starts switched on when added (as picked for it).
    pub starts_on: bool,
    build: fn() -> EventRule,
}

impl Template {
    /// The rule, on every server, its posts in `channel` (none: left for an editor to pick); on or off as the template
    /// starts, and off whatever it says when it reads the teams' sizes ([`EventRule::reads_teams`]).
    pub fn rule(&self, channel: Option<&str>) -> EventRule {
        let mut rule = (self.build)();
        rule.name = self.name.to_owned();
        rule.servers = Scope::Every;
        rule.on = self.starts_on && !rule.starts_off();
        with_channel(rule, channel)
    }

    /// Whether it starts switched off (as picked, or it reads the teams' sizes): an editor offers to add it off
    /// only.
    pub fn starts_off(&self) -> bool {
        !self.starts_on || (self.build)().starts_off()
    }

    /// Whether it posts to Discord (and so wants a channel).
    pub fn posts(&self) -> bool {
        posts_in(&(self.build)())
    }
}

/// Whether a rule posts to Discord, from THEN or OTHERWISE.
pub fn posts_in(rule: &EventRule) -> bool {
    rule.then.iter().chain(&rule.otherwise).any(|s| matches!(s, Step::Post { .. }))
}

/// The rule with every post, THEN's and OTHERWISE's, in `channel` (none: left for an editor to pick).
pub fn with_channel(mut rule: EventRule, channel: Option<&str>) -> EventRule {
    for step in rule.then.iter_mut().chain(rule.otherwise.iter_mut()) {
        if let Step::Post { channel: to, .. } = step {
            *to = channel.unwrap_or_default().trim().to_owned();
        }
    }
    rule
}

/// The template by its key (any case).
pub fn find(key: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.key.eq_ignore_ascii_case(key.trim()))
}

/// Its name as a picker lists it: "(starts off)" after one that starts switched off.
pub fn label(template: &Template) -> String {
    if template.starts_off() { format!("{} (starts off)", template.name) } else { template.name.to_owned() }
}

/// Whether it starts on, in a line, beside what it does.
pub fn starts(template: &Template) -> &'static str {
    if template.starts_off() { "Starts switched off when added: turn it on in the list once it's as you want it." } else { "Starts on when added." }
}

fn say(text: &str) -> Step {
    Step::Say { to: Where::Here, text: text.to_owned(), color: None }
}

fn tell_staff(text: &str) -> Step {
    Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: text.to_owned() }
}

fn post(text: &str) -> Step {
    Step::Post { channel: String::new(), text: text.to_owned() }
}

fn someone_on() -> Condition {
    Condition::Players { server: None, at_least: 1, at_most: 128 }
}

fn rule(when: Trigger, only_if: Vec<Condition>, then: Vec<Step>, cooldown: Option<u32>, per_hour: Option<u32>) -> EventRule {
    let mut rule = EventRule::new("template", when, then);
    rule.only_if = only_if;
    if let Some(cooldown) = cooldown {
        rule.cooldown = cooldown;
    }
    if let Some(per_hour) = per_hour {
        rule.per_hour = per_hour;
    }
    rule
}

/// Every template, grouped by what starts them: players coming and going, the game, timers, the server's health and
/// its count, and Discord.
pub const TEMPLATES: [Template; 38] = [
    // ---- players coming and going
    Template {
        key: "welcome",
        name: "A private hello for each player who joins",
        about: "Tells each player who joins, privately, where they are and that !help lists what they can use.",
        starts_on: true,
        build: || rule(Trigger::Join, vec![], vec![Step::TellPlayer { text: "Hi {player}, welcome to {server}. Type !help to see what you can use here.".into() }], None, None),
    },
    Template {
        key: "members-back",
        name: "Members greeted as they arrive",
        about: "Says in chat when a member (or anyone of a higher rank) joins, at most once in 10 minutes for each.",
        starts_on: true,
        build: || {
            rule(Trigger::Join, vec![Condition::PlayerRank { rank: Rank::Member, or_above: true }], vec![say("{player} is here. Good to have you back!")], Some(600), None)
        },
    },
    Template {
        key: "staff-on-duty",
        name: "Staff on duty, said as they join",
        about: "Says in chat that a moderator or above has joined, so players know someone's there to help.",
        starts_on: false,
        build: || {
            rule(Trigger::Join, vec![Condition::PlayerRank { rank: Rank::Moderator, or_above: true }], vec![say("{player} is on duty here. Ask them if you need a hand.")], Some(600), None)
        },
    },
    Template {
        key: "weekend-hello",
        name: "A weekend hello",
        about: "On Saturdays and Sundays, tells each player who joins that it's the weekend crowd.",
        starts_on: false,
        build: || {
            rule(
                Trigger::Join,
                vec![Condition::Day { days: vec![Day::Saturday, Day::Sunday] }],
                vec![Step::TellPlayer { text: "Happy weekend, {player}. {players} on {server} right now: have fun.".into() }],
                None,
                None,
            )
        },
    },
    // ---- the game
    Template {
        key: "game-start",
        name: "Say what's starting",
        about: "Says the game type and map as each game starts.",
        starts_on: true,
        build: || rule(Trigger::GameStart, vec![someone_on()], vec![say("{mode} on {map} is starting. Good luck, all {players} of you.")], None, None),
    },
    Template {
        key: "game-end",
        name: "Thanks after each game",
        about: "Thanks everyone as each game ends.",
        starts_on: true,
        build: || rule(Trigger::GameEnd, vec![someone_on()], vec![say("Good game, everyone. Thanks for playing on {server}.")], None, None),
    },
    Template {
        key: "ballot-open",
        name: "A nudge to vote on what's next",
        about: "On a playlist server, reminds players to vote as the ballot for the next game opens.",
        starts_on: true,
        build: || rule(Trigger::Ballot, vec![someone_on()], vec![say("Voting's open: pick what plays next.")], None, None),
    },
    Template {
        key: "shuffle-team-games",
        name: "Lopsided teams shuffled as a team game starts",
        about: "Shuffles the teams when a game with \"team\" in its type starts with 4 or more on and its teams 2 or more apart, and says so. Starts switched off: check the gap, then turn it on.",
        starts_on: false,
        build: || {
            rule(
                Trigger::GameStart,
                vec![
                    Condition::Mode { words: "team".into() },
                    Condition::Players { server: None, at_least: 4, at_most: 128 },
                    Condition::TeamsUneven { gap: crate::balance::GAP as u32 },
                ],
                vec![Step::Shuffle, say("Teams shuffled for a fair start.")],
                Some(60),
                None,
            )
        },
    },
    Template {
        key: "first-kill",
        name: "The game's first kill",
        about: "Says who scored the first kill of each game, and on whom.",
        starts_on: true,
        build: || rule(Trigger::FirstKill, vec![], vec![say("{player} opened the scoring on {victim}.")], None, None),
    },
    Template {
        key: "kills-25",
        name: "25 kills in a game",
        about: "Says when a player reaches 25 kills in one game.",
        starts_on: true,
        build: || rule(Trigger::KillsReached { kills: 25 }, vec![], vec![say("{player} has 25 kills this game.")], None, None),
    },
    Template {
        key: "big-medals",
        name: "The big medals, said in chat",
        about: "Says each Killtacular or better, and each Running Riot or better.",
        starts_on: true,
        build: || {
            let medals = ["Killtacular", "Killtrocity", "Killimanjaro", "Killtastrophe", "Killpocalypse", "Killionaire", "Running Riot", "Rampage", "Untouchable", "Invincible"];
            rule(Trigger::Medal { medals: medals.iter().map(|m| (*m).to_owned()).collect() }, vec![], vec![say("{medal} for {player}!")], None, Some(240))
        },
    },
    Template {
        key: "perfection-everywhere",
        name: "A Perfection, said on every server",
        about: "When someone finishes a game without dying, every server hears about it.",
        starts_on: true,
        build: || {
            rule(Trigger::Medal { medals: vec!["Perfection".into()] }, vec![], vec![Step::Say { to: Where::Every, text: "{player} just won a game on {server} without dying once: Perfection!".into(), color: None }], None, Some(60))
        },
    },
    // ---- staff
    Template {
        key: "betrayal-to-staff",
        name: "Betrayals told to staff",
        about: "Tells every moderator or above on any server, privately, when a player kills a teammate.",
        starts_on: true,
        build: || rule(Trigger::Betrayal, vec![], vec![tell_staff("{player} betrayed {victim} on {server}.")], Some(30), None),
    },
    Template {
        key: "kick-vote-to-staff",
        name: "Kick votes told to staff",
        about: "Tells staff on any server, privately, and posts to Discord, when a player calls a vote to kick someone.",
        starts_on: true,
        build: || {
            rule(Trigger::Vote { subject: Some("kick".into()) }, vec![], vec![tell_staff("{player} called a vote to kick {target} on {server}."), post("{player} called a vote to kick {target} on {server}.")], Some(60), None)
        },
    },
    Template {
        key: "staff-on-reminder",
        name: "Who's on staff, every 20 minutes",
        about: "Every 20 minutes, while a moderator or above is on, names the staff on now.",
        starts_on: false,
        build: || {
            rule(
                Trigger::Every { minutes: 20 },
                vec![someone_on(), Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: true }],
                vec![say("Staff on now: {staff}.")],
                None,
                None,
            )
        },
    },
    // ---- timers
    Template {
        key: "rules-reminder",
        name: "The house rules, every 45 minutes",
        about: "A short reminder of how to play here, every 45 minutes while someone's on. Put your own rules in it.",
        starts_on: false,
        build: || rule(Trigger::Every { minutes: 45 }, vec![someone_on()], vec![say("House rules: play fair, keep chat friendly, no cheating. Enjoy yourselves.")], None, None),
    },
    Template {
        key: "discord-invite",
        name: "Your Discord, every hour",
        about: "Every hour while someone's on, the invite to your Discord. Put your own link in it.",
        starts_on: false,
        build: || rule(Trigger::Every { minutes: 60 }, vec![someone_on()], vec![say("Come and talk to us on Discord: put your invite here.")], None, None),
    },
    Template {
        key: "game-night",
        name: "Friday game night",
        about: "At 20:00 on Fridays (this machine's clock), says game night has started on each server that's up.",
        starts_on: false,
        build: || rule(Trigger::At { clock: "0 20 * * 5".into() }, vec![], vec![say("Game night has started! Bring your friends to {server}.")], None, None),
    },
    // ---- the server's health and its count
    Template {
        key: "low-frame-rate",
        name: "Low frame rate: staff told, players warned",
        about: "When the frame rate falls under 30, tells staff privately and lets the players know it's been seen.",
        starts_on: true,
        build: || {
            rule(
                Trigger::FrameRateUnder { fps: 30 },
                vec![],
                vec![tell_staff("{server} is running at {fps} frames a second with {players} on."), say("The server is struggling ({fps} fps). Staff have been told.")],
                Some(900),
                None,
            )
        },
    },
    Template {
        key: "frame-rate-back",
        name: "Frame rate back to normal, told to staff",
        about: "Tells staff privately when the frame rate is back to 55 or more.",
        starts_on: true,
        build: || rule(Trigger::FrameRateBack { fps: 55 }, vec![], vec![tell_staff("{server} is back to {fps} frames a second.")], Some(900), None),
    },
    Template {
        key: "full-server",
        name: "A thank-you when the server fills",
        about: "Thanks the players when every slot is taken.",
        starts_on: true,
        build: || rule(Trigger::Full, vec![], vec![say("{server} is full: {players} of {slots}. Thanks for filling it up!")], Some(900), None),
    },
    Template {
        key: "quiet-server",
        name: "When it gets quiet",
        about: "When fewer than 3 are left on, asks those still there to bring a friend.",
        starts_on: true,
        build: || rule(Trigger::PlayersUnder { players: 3 }, vec![someone_on()], vec![say("It's gone quiet on {server}. Invite a friend and we'll get a game going.")], Some(1800), None),
    },
    // ---- Discord
    Template {
        key: "busy-to-discord",
        name: "Busy server, posted to Discord",
        about: "Posts to Discord when 8 or more are on, to bring more people in.",
        starts_on: true,
        build: || rule(Trigger::PlayersUpTo { players: 8 }, vec![], vec![post("{server} is busy: {players} of {slots} on, playing {mode} on {map}. Come and join!")], Some(1800), None),
    },
    Template {
        key: "full-to-discord",
        name: "Full server, posted to Discord",
        about: "Posts to Discord when every slot is taken.",
        starts_on: true,
        build: || rule(Trigger::Full, vec![], vec![post("{server} is full ({players} of {slots}).")], Some(900), None),
    },
    Template {
        key: "empty-to-discord",
        name: "Empty server, posted to Discord",
        about: "Posts to Discord when the last player leaves.",
        starts_on: false,
        build: || rule(Trigger::Empty, vec![], vec![post("{server} has emptied. Come and start the next game.")], Some(1800), None),
    },
    Template {
        key: "outage-to-discord",
        name: "A server down 2 minutes, posted to Discord",
        about: "Posts to Discord when a server has been down 2 minutes without being stopped on purpose.",
        starts_on: true,
        build: || rule(Trigger::Down { seconds: 120 }, vec![], vec![post("{server} has been down {down}. Huragok is on it.")], Some(1800), None),
    },
    Template {
        key: "back-up",
        name: "A server back up: staff and Discord told",
        about: "When a server is back after an outage, tells staff on the other servers privately and posts to Discord.",
        starts_on: true,
        build: || {
            rule(Trigger::Back, vec![], vec![Step::TellStaff { rank: Rank::Moderator, place: Place::Others, text: "{server} is back up.".into() }, post("{server} is back up.")], Some(300), None)
        },
    },
    Template {
        key: "hourly-status",
        name: "Each server's count, posted every hour",
        about: "Every hour, posts each server's count and what it's playing to Discord.",
        starts_on: false,
        build: || rule(Trigger::Every { minutes: 60 }, vec![], vec![post("{server}: {players} of {slots} on, {mode} on {map}.")], None, None),
    },
    // ---- the next round (design/event-rules-next.md): rules that kick, mark and count
    Template {
        key: "name-guard",
        name: "Name guard: one name, one player",
        about: "Kicks anyone who joins under a name that belongs to someone else (nobody is kept out: they can come back under another name). Put the name and its owner's player ID in.",
        starts_on: false,
        build: || {
            rule(
                Trigger::Join,
                vec![Condition::NameIs { name: "Their Name".into() }, Condition::Not { condition: Box::new(Condition::PlayerId { ids: vec![super::plan::EXAMPLE_ID.to_owned()] }) }],
                vec![Step::Kick { reason: "That name belongs to someone else here: please change it and come back.".into() }],
                Some(0),
                None,
            )
        },
    },
    Template {
        key: "kick-vote-wars",
        name: "No kick vote wars",
        about: "No kick vote on whoever tried to kick you, for half an hour, and no second kick vote on the same player for an hour: the vote is cancelled and its caller told how long is left.",
        starts_on: false,
        build: || {
            let pair = |on, about| Whom::pair(on, about);
            let mut rule = rule(
                Trigger::Vote { subject: Some("kick".into()) },
                vec![Condition::AnyOf {
                    conditions: vec![
                        Condition::Marked { mark: "kick_voted_by".into(), whom: pair(Someone::Player, Someone::Target), here: false },
                        Condition::Marked { mark: "kick_voted".into(), whom: pair(Someone::Player, Someone::Target), here: false },
                    ],
                }],
                vec![Step::CancelVote, Step::TellPlayer { text: "You can't call a kick vote on {target} yet ({left} left).".into() }],
                Some(0),
                None,
            );
            rule.otherwise = vec![
                Step::Mark { mark: "kick_voted".into(), whom: pair(Someone::Player, Someone::Target), seconds: Some(3600), here: false },
                Step::Mark { mark: "kick_voted_by".into(), whom: pair(Someone::Target, Someone::Player), seconds: Some(1800), here: false },
            ];
            rule
        },
    },
    Template {
        key: "first-time-hello",
        name: "A first-timer welcomed by everyone",
        about: "Says in chat when someone joins any of the servers for the first time ever, so the regulars say hello.",
        starts_on: true,
        build: || rule(Trigger::FirstJoin, vec![], vec![say("It's {player}'s first time here: say hello!")], None, None),
    },
    Template {
        key: "hundredth-visit",
        name: "A hundredth visit marked",
        about: "Says in chat when a player joins for the hundredth time.",
        starts_on: true,
        build: || rule(Trigger::Join, vec![Condition::Visits { span: Span::between(100, 100) }], vec![say("{player} is here for the 100th time. Thanks for sticking around!")], None, None),
    },
    Template {
        key: "gg-back",
        name: "GG said back",
        about: "Says gg back when a player says gg or good game, at most once a minute on each server.",
        starts_on: false,
        build: || {
            rule(Trigger::Chat { words: vec!["gg".into(), "good game".into()], channel: None }, vec![], vec![say("gg {player}!")], Some(60), Some(30))
        },
    },
    Template {
        key: "holiday-hello",
        name: "A holiday hello",
        about: "From 24 to 26 December, tells each player who joins, privately, happy holidays.",
        starts_on: false,
        build: || rule(Trigger::Join, vec![Condition::Date { from: "12-24".into(), to: "12-26".into() }], vec![Step::TellPlayer { text: "Happy holidays, {player}!".into() }], None, None),
    },
    Template {
        key: "kills-today",
        name: "Each player's kills today, counted",
        about: "Counts each player's kills today (back to 0 at midnight) for other rules to read: {count:kills_today}, or a counter trigger such as counter kills_today killer daily 50.",
        starts_on: true,
        build: || {
            let kills_today = Counter { name: "kills_today".into(), of: CounterOf::Each(Someone::Killer), reset: Reset::Daily };
            rule(Trigger::Death, vec![], vec![Step::Count { counter: kills_today, change: Change::By(1) }], None, None)
        },
    },
    // ---- tiers B and C (design/event-rules-next.md): rules that answer the vote gate and change live settings, each
    // starting off
    Template {
        key: "kick-vote-wars-gate",
        name: "No kick vote wars, at the vote gate",
        about: "As No kick vote wars, but the call is turned down at the vote gate before anyone sees it, and its caller can call again. Needs the gate in the server's dedicated.toml, added by hand: [defaults.votes.gate] with enabled = true, timeout_ms = 5000 and default_allow = true.",
        starts_on: false,
        build: || {
            let pair = |on, about| Whom::pair(on, about);
            let mut rule = rule(
                Trigger::VoteGate { subject: Some("kick".into()) },
                vec![Condition::AnyOf {
                    conditions: vec![
                        Condition::Marked { mark: "kick_voted_by".into(), whom: pair(Someone::Player, Someone::Target), here: false },
                        Condition::Marked { mark: "kick_voted".into(), whom: pair(Someone::Player, Someone::Target), here: false },
                    ],
                }],
                vec![Step::DenyVote { reason: "You can't call a kick vote on {target} yet ({left} left).".into() }],
                Some(0),
                None,
            );
            rule.otherwise = vec![
                Step::AllowVote,
                Step::Mark { mark: "kick_voted".into(), whom: pair(Someone::Player, Someone::Target), seconds: Some(3600), here: false },
                Step::Mark { mark: "kick_voted_by".into(), whom: pair(Someone::Target, Someone::Player), seconds: Some(1800), here: false },
            ];
            rule
        },
    },
    Template {
        key: "full-server-name",
        name: "The server's name says how many are on",
        about: "Every minute, renames the server live to say how many are on, as the server list shows it. Its own name goes back at the server's next restart.",
        starts_on: false,
        build: || rule(Trigger::Every { minutes: 1 }, vec![], vec![Step::ServerName { text: "{server} ({players}/{slots} on)".into() }], None, None),
    },
    Template {
        key: "late-night-weights",
        name: "Late-night playlist weights",
        about: "From 23:00 to 06:59 on a playlist server, Slayer weighs 10 on the ballot and Infection 0; the rest of the day both go back to the file's weights. Put your own game types in.",
        starts_on: false,
        build: || {
            let weigh = |name: &str, weight: Option<u32>| Step::Weight { of: "gametype".into(), name: name.into(), mode: None, weight };
            let mut rule = rule(
                Trigger::Every { minutes: 30 },
                vec![Condition::Time { from: "23:00".into(), to: "06:59".into() }],
                vec![weigh("Slayer", Some(10)), weigh("Infection", Some(0))],
                None,
                None,
            );
            rule.otherwise = vec![weigh("Slayer", None), weigh("Infection", None)];
            rule
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_a_rule_that_checks_with_a_unique_key_and_name() {
        let mut keys = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for template in &TEMPLATES {
            assert!(keys.insert(template.key) && names.insert(template.name), "{} is one of a kind", template.key);
            assert!(template.key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{}", template.key);
            let channel = template.posts().then_some("123456789012345678");
            let rule = template.rule(channel).checked().unwrap_or_else(|why| panic!("{}: {why}", template.key));
            assert_eq!(rule.name, template.name);
            assert!(rule.servers == Scope::Every && rule.id == 0);
            assert_eq!((rule.on, template.starts_off()), (template.starts_on && !rule.reads_teams(), !template.starts_on || rule.reads_teams()), "{}: as it starts, never on reading the teams", template.key);
            if template.posts() {
                assert!(template.rule(None).checked().unwrap_err().contains("needs its Discord channel"), "{}: a post waits for its channel", template.key);
            }
        }
        assert!(TEMPLATES.len() >= 20, "a real library");
        assert_eq!(find(" Welcome ").map(|t| t.key), Some("welcome"));
        assert!(find("nope").is_none());
    }

    #[test]
    fn the_library_covers_the_triggers_and_one_that_acts_on_a_player_starts_off() {
        let kinds: std::collections::HashSet<&str> = TEMPLATES.iter().map(|t| t.rule(Some("123456789012345678")).when.kind()).collect();
        for kind in ["join", "game_start", "game_end", "ballot", "first_kill", "kills_reached", "medal", "betrayal", "vote", "every", "at", "frame_rate_under", "frame_rate_back", "full", "empty", "players_up_to", "players_under", "down", "back"] {
            assert!(kinds.contains(kind), "a template for {kind}");
        }
        for kind in ["first_join", "death", "chat"] {
            assert!(kinds.contains(kind), "a template for {kind}");
        }
        for template in &TEMPLATES {
            let rule = template.rule(Some("123456789012345678"));
            let acts = rule.then.iter().chain(&rule.otherwise).any(|s| s.acts_on_player() || matches!(s, Step::CancelVote));
            assert!(!acts || template.starts_off(), "{}: kicks, mutes, moves or cancels, so it's tried first", template.key);
        }
    }

    #[test]
    fn the_name_guard_and_kick_vote_wars_are_the_plans_own() {
        let guard = find("name-guard").unwrap().rule(None);
        assert!(!guard.on && guard.only_if.iter().any(Condition::about_player));
        let wars = find("kick-vote-wars").unwrap().rule(None);
        assert_eq!(wars.otherwise.len(), 2);
        assert!(!wars.on);
    }

    #[test]
    fn the_tier_c_templates_start_off_and_the_gates_answers_without_waiting() {
        let gate = find("kick-vote-wars-gate").unwrap().rule(None).checked().unwrap();
        assert!(!gate.on && gate.when == Trigger::VoteGate { subject: Some("kick".into()) });
        assert_eq!((gate.then[0].kind(), gate.otherwise[0].kind()), ("deny_vote", "allow_vote"), "a call at the gate answered at once, either way");
        let name = find("full-server-name").unwrap().rule(None);
        assert!(!name.on && name.changes_live() && name.reset_at_restart, "its own name back at the next restart");
        let weights = find("late-night-weights").unwrap().rule(None);
        assert!(!weights.on && weights.otherwise.iter().all(|s| matches!(s, Step::Weight { weight: None, .. })), "back by morning");
    }

    #[test]
    fn the_shuffle_template_shuffles_only_lopsided_teams_and_starts_off() {
        // Decided 4 December 2026: added, but never run by itself until it's turned on
        let shuffle = find("shuffle-team-games").unwrap();
        let rule = shuffle.rule(None);
        assert!(rule.only_if.contains(&Condition::TeamsUneven { gap: 2 }) && rule.then.contains(&Step::Shuffle));
        assert!(!rule.on && shuffle.starts_off());
    }

    #[test]
    fn each_template_starts_on_or_off_as_picked_and_the_pickers_say_which() {
        // Picked 22 December 2026: 19 on, 9 off; the next round's (29 December 2026): 3 on, 4 off
        let starting_off: Vec<&str> = TEMPLATES.iter().filter(|t| t.starts_off()).map(|t| t.key).collect();
        assert_eq!(starting_off, [
            "staff-on-duty",
            "weekend-hello",
            "shuffle-team-games",
            "staff-on-reminder",
            "rules-reminder",
            "discord-invite",
            "game-night",
            "empty-to-discord",
            "hourly-status",
            "name-guard",
            "kick-vote-wars",
            "gg-back",
            "holiday-hello",
            "kick-vote-wars-gate",
            "full-server-name",
            "late-night-weights"
        ]);
        assert_eq!(TEMPLATES.iter().filter(|t| t.rule(Some("123456789012345678")).on).count(), 22);
        let game_night = find("game-night").unwrap();
        assert_eq!((label(game_night), starts(game_night)), ("Friday game night (starts off)".to_owned(), "Starts switched off when added: turn it on in the list once it's as you want it."));
        let welcome = find("welcome").unwrap();
        assert_eq!((label(welcome), starts(welcome)), (welcome.name.to_owned(), "Starts on when added."));
        // Its line promises nothing Huragok can't do
        let empty = find("empty-to-discord").unwrap().rule(Some("123456789012345678"));
        assert_eq!(empty.then, [Step::Post { channel: "123456789012345678".into(), text: "{server} has emptied. Come and start the next game.".into() }]);
    }
}
