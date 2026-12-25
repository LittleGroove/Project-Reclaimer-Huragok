//! The templates a rule starts from (stage 6; decided 3 December 2026: more than eight, a real library, every one
//! in Huragok's own words). Each is a whole rule, checked like any other, on every server: an editor opens it as a
//! starting point, to change before or after it's saved. A template that posts to Discord takes the channel picked
//! (any channel the bot can post in, as decided); without one, its posts wait for one to be picked.
//!
//! ONI RCON had 63; these are Huragok's own, across the triggers, and none of them kicks, bans or mutes (rules never
//! do). None changes what plays (D28): a shuffle is a step rules have (D32).
//!
//! **Each carries its own start** (picked 22 December 2026: 19 on, 9 off), and the
//! pickers say which; its line says what it does once on. One that reads the teams' sizes (`teams_uneven`) starts off
//! whatever it says, for the host to set its gap and turn on (decided 4 December 2026: it never runs
//! by itself until it's turned on), and the database's writer keeps it so.

use super::blocks::{Condition, Day, Place, Step, Trigger, Where};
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
        rule.on = self.starts_on && !rule.reads_teams();
        for step in &mut rule.then {
            if let Step::Post { channel: to, .. } = step {
                *to = channel.unwrap_or_default().trim().to_owned();
            }
        }
        rule
    }

    /// Whether it starts switched off (as picked, or it reads the teams' sizes): an editor offers to add it off
    /// only.
    pub fn starts_off(&self) -> bool {
        !self.starts_on || (self.build)().reads_teams()
    }

    /// Whether it posts to Discord (and so wants a channel).
    pub fn posts(&self) -> bool {
        (self.build)().then.iter().any(|s| matches!(s, Step::Post { .. }))
    }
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
    Step::Say { to: Where::Here, text: text.to_owned() }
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
pub const TEMPLATES: [Template; 28] = [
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
            rule(Trigger::Medal { medals: vec!["Perfection".into()] }, vec![], vec![Step::Say { to: Where::Every, text: "{player} just won a game on {server} without dying once: Perfection!".into() }], None, Some(60))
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
    fn the_library_covers_the_triggers_and_none_acts_on_a_player_beyond_a_shuffle() {
        let kinds: std::collections::HashSet<&str> = TEMPLATES.iter().map(|t| t.rule(Some("123456789012345678")).when.kind()).collect();
        for kind in ["join", "game_start", "game_end", "ballot", "first_kill", "kills_reached", "medal", "betrayal", "vote", "every", "at", "frame_rate_under", "frame_rate_back", "full", "empty", "players_up_to", "players_under", "down", "back"] {
            assert!(kinds.contains(kind), "a template for {kind}");
        }
        for template in &TEMPLATES {
            let rule = template.rule(Some("123456789012345678"));
            assert!(!rule.then.iter().any(|s| matches!(s, Step::MovePlayer { .. } | Step::CancelVote)), "{}", template.key);
        }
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
        // Picked 22 December 2026: 19 on, 9 off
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
            "hourly-status"
        ]);
        assert_eq!(TEMPLATES.iter().filter(|t| t.rule(Some("123456789012345678")).on).count(), 19);
        let game_night = find("game-night").unwrap();
        assert_eq!((label(game_night), starts(game_night)), ("Friday game night (starts off)".to_owned(), "Starts switched off when added: turn it on in the list once it's as you want it."));
        let welcome = find("welcome").unwrap();
        assert_eq!((label(welcome), starts(welcome)), (welcome.name.to_owned(), "Starts on when added."));
        // Its line promises nothing Huragok can't do
        let empty = find("empty-to-discord").unwrap().rule(Some("123456789012345678"));
        assert_eq!(empty.then, [Step::Post { channel: "123456789012345678".into(), text: "{server} has emptied. Come and start the next game.".into() }]);
    }
}
