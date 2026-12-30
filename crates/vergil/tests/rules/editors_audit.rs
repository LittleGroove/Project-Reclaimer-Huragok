//! The editors' audit (`design/event-rules-next.md`, stage 9): every block kind written as its line and read back is
//! the same block, with odd values (names with spaces, `*` ends, commas and colons in messages, unicode, the longest
//! text, 0 and the edges of every range), and a whole rule read back from its lines, as Discord's form and
//! `huragok event-rules show` then `edit` do it. A kind added without a case here fails to compile (the matches below
//! have no `_` arm), and one with a case but no sample fails the test.

use std::collections::BTreeSet;

use vergil::Rank;
use vergil::event_rules::templates::TEMPLATES;
use vergil::event_rules::{
    Change, Condition, Counter, CounterOf, Day, EventRule, Game, LONGEST, Names, PHASES, Place, Reset, Scope, ServerState, Silence, Someone, Span, Step, TEAMS, TURNS_MOST,
    Trigger, Voice, VoteEnd, Where, Whom, lines, read,
};

fn with<T>(f: impl FnOnce(&Names<'_>) -> T) -> T {
    let servers = vec![(1, "Alpha".to_owned()), (2, "Big Team".to_owned()), (3, "Ärger Ω".to_owned())];
    let channels = vec![("123456789012345678".to_owned(), "staff".to_owned())];
    f(&Names { servers: &servers, channels: &channels })
}

const ID: &str = "123456789012345678";

fn hex(n: u32) -> String {
    format!("{n:064x}")
}

/// 240 characters of words, a comma and a colon among them, unicode too: the longest a message is.
fn longest() -> String {
    let start = "Ünïcödé, {player}: “quoted” — ";
    let mut text = start.to_owned();
    while text.chars().count() < 240 {
        text.push('x');
    }
    text
}

fn counter(name: &str, of: CounterOf, reset: Reset) -> Counter {
    Counter { name: name.to_owned(), of, reset }
}

// ---- every kind: a case each, so a new kind can't slip past --------------------------------------------------------

fn trigger_case(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Medal { .. } => "medal",
        Trigger::FirstKill => "first_kill",
        Trigger::KillsReached { .. } => "kills_reached",
        Trigger::Betrayal => "betrayal",
        Trigger::FrameRateUnder { .. } => "frame_rate_under",
        Trigger::FrameRateBack { .. } => "frame_rate_back",
        Trigger::Join => "join",
        Trigger::Leave => "leave",
        Trigger::Vote { .. } => "vote",
        Trigger::GameStart => "game_start",
        Trigger::GameEnd => "game_end",
        Trigger::Ballot => "ballot",
        Trigger::Down { .. } => "down",
        Trigger::Back => "back",
        Trigger::Full => "full",
        Trigger::Empty => "empty",
        Trigger::PlayersUpTo { .. } => "players_up_to",
        Trigger::PlayersUnder { .. } => "players_under",
        Trigger::Every { .. } => "every",
        Trigger::At { .. } => "at",
        Trigger::Chat { .. } => "chat",
        Trigger::FirstJoin => "first_join",
        Trigger::BackAfter { .. } => "back_after",
        Trigger::NewName => "new_name",
        Trigger::OnFor { .. } => "on_for",
        Trigger::Death => "death",
        Trigger::Suicide => "suicide",
        Trigger::TeamChanged => "team_changed",
        Trigger::RankGiven { .. } => "rank_given",
        Trigger::RankTaken => "rank_taken",
        Trigger::Linked => "linked",
        Trigger::Cheat => "cheat",
        Trigger::ServerStarted => "server_started",
        Trigger::ServerRestarted => "server_restarted",
        Trigger::UpdateWaiting => "update_waiting",
        Trigger::Counter { .. } => "counter",
        Trigger::VoteEnded { .. } => "vote_ended",
        Trigger::Refused => "refused",
        Trigger::TeamScore { .. } => "team_score",
        Trigger::PollAnswered { .. } => "poll_answered",
        Trigger::VoteGate { .. } => "vote_gate",
        Trigger::BotJoin { .. } => "bot_join",
        Trigger::BotLeave { .. } => "bot_leave",
        Trigger::PanelPress { .. } => "panel_press",
    }
}

pub(crate) fn condition_case(condition: &Condition) -> &'static str {
    match condition {
        Condition::Players { .. } => "players",
        Condition::StaffOn { on: true, .. } => "staff_on",
        Condition::StaffOn { on: false, .. } => "staff_off",
        Condition::PlayerRank { .. } => "player_rank",
        Condition::Kd { .. } => "kd",
        Condition::Day { .. } => "day",
        Condition::Time { .. } => "time",
        Condition::FrameRateUnder { .. } => "frame_rate_under",
        Condition::Map { .. } => "map",
        Condition::Mode { .. } => "mode",
        Condition::ServerIs { .. } => "server_is",
        Condition::TeamsUneven { .. } => "teams_uneven",
        Condition::Not { .. } => "not",
        Condition::AnyOf { .. } => "any_of",
        Condition::NameIs { .. } => "name_is",
        Condition::NameHas { .. } => "name_has",
        Condition::PlayerId { .. } => "player_id",
        Condition::Marked { .. } => "marked",
        Condition::FirstTime => "first_time",
        Condition::Visits { .. } => "visits",
        Condition::KnownFor { .. } => "known_for",
        Condition::Linked => "linked",
        Condition::Team { .. } => "team",
        Condition::Alive => "alive",
        Condition::Kills { .. } => "kills",
        Condition::Deaths { .. } => "deaths",
        Condition::Betrayals { .. } => "betrayals",
        Condition::Suicides { .. } => "suicides",
        Condition::Muted => "muted",
        Condition::Strikes { .. } => "strikes",
        Condition::Counter { .. } => "counter",
        Condition::Chance { .. } => "chance",
        Condition::Date { .. } => "date",
        Condition::Phase { .. } => "phase",
        Condition::TeamSize { .. } => "team_size",
        Condition::TargetRank { .. } => "target_rank",
        Condition::Tag { .. } => "tag",
        Condition::Device { .. } => "device",
        Condition::Score { .. } => "score",
        Condition::ScoreGap { .. } => "score_gap",
        Condition::NextIs { .. } => "next_is",
    }
}

pub(crate) fn step_case(step: &Step) -> &'static str {
    match step {
        Step::Say { .. } => "say",
        Step::SayInTurn { .. } => "say_in_turn",
        Step::TellPlayer { .. } => "tell_player",
        Step::TellStaff { .. } => "tell_staff",
        Step::CancelVote => "cancel_vote",
        Step::Shuffle => "shuffle",
        Step::MovePlayer { .. } => "move_player",
        Step::Wait { .. } => "wait",
        Step::Post { .. } => "post",
        Step::Kick { .. } => "kick",
        Step::KickFor { .. } => "kick_for",
        Step::Mute { .. } => "mute",
        Step::SayRandom { .. } => "say_random",
        Step::Note { .. } => "note",
        Step::Balance => "balance",
        Step::Voice { .. } => "voice",
        Step::Count { .. } => "count",
        Step::Mark { .. } => "mark",
        Step::Unmark { .. } => "unmark",
        Step::Poll { .. } => "poll",
        Step::Dm { .. } => "dm",
        Step::AllowVote => "allow_vote",
        Step::DenyVote { .. } => "deny_vote",
        Step::StartVote { .. } => "start_vote",
        Step::PassVote => "pass_vote",
        Step::NextMap { .. } => "next_map",
        Step::QueueAdd { .. } => "queue_add",
        Step::QueueClear => "queue_clear",
        Step::Load { .. } => "load",
        Step::Next => "next",
        Step::Replay => "replay",
        Step::EndRound => "end_round",
        Step::EndGame => "end_game",
        Step::Forge { .. } => "forge",
        Step::ServerName { .. } => "server_name",
        Step::MaxPing { .. } => "max_ping",
        Step::TeamCount { .. } => "team_count",
        Step::Joins { .. } => "joins",
        Step::Weight { .. } => "weight",
        Step::SaveState => "save_state",
        Step::SaveForge { .. } => "save_forge",
        Step::RestartWhenEmpty => "restart_when_empty",
        Step::RestartAfterGame => "restart_after_game",
        Step::Panel { .. } => "panel",
        Step::PanelUpdate { .. } => "panel_update",
        Step::PanelHide { .. } => "panel_hide",
    }
}

// ---- the samples: every kind, its odd values ----------------------------------------------------------------------

fn triggers() -> Vec<Trigger> {
    let mut out = vec![
        Trigger::Medal { medals: vec![] },
        Trigger::Medal { medals: vergil::event_rules::medals().iter().map(|m| (*m).to_owned()).collect() },
        Trigger::FirstKill,
        Trigger::KillsReached { kills: 1 },
        Trigger::KillsReached { kills: 500 },
        Trigger::Betrayal,
        Trigger::FrameRateUnder { fps: 5 },
        Trigger::FrameRateUnder { fps: 59 },
        Trigger::FrameRateBack { fps: 5 },
        Trigger::FrameRateBack { fps: 60 },
        Trigger::Join,
        Trigger::Leave,
        Trigger::Vote { subject: None },
        Trigger::Vote { subject: Some("kick".into()) },
        Trigger::Vote { subject: Some("end_game".into()) },
        Trigger::GameStart,
        Trigger::GameEnd,
        Trigger::Ballot,
        Trigger::Down { seconds: 15 },
        Trigger::Down { seconds: 3600 },
        Trigger::Back,
        Trigger::Full,
        Trigger::Empty,
        Trigger::PlayersUpTo { players: 1 },
        Trigger::PlayersUpTo { players: 128 },
        Trigger::PlayersUnder { players: 1 },
        Trigger::PlayersUnder { players: 128 },
        Trigger::Every { minutes: 1 },
        Trigger::Every { minutes: 10_080 },
        Trigger::At { clock: "0 20 * * 5".into() },
        Trigger::At { clock: "*/15 8-17 1,15 * 1-5".into() },
        Trigger::Chat { words: vec!["gg".into(), "good game".into(), "*noob*".into(), "ünïcödé".into()], channel: None },
        Trigger::Chat { words: vec!["gl hf".into()], channel: Some("team".into()) },
        Trigger::Chat { words: vec!["wp".into()], channel: Some("global".into()) },
        Trigger::Chat { words: vec![":)".into(), "gg".into()], channel: None },
        Trigger::Chat { words: (0..32).map(|n| format!("{n:0>40}")).collect(), channel: None },
        Trigger::FirstJoin,
        Trigger::BackAfter { days: 1 },
        Trigger::BackAfter { days: 3650 },
        Trigger::NewName,
        Trigger::OnFor { minutes: 1 },
        Trigger::OnFor { minutes: 1440 },
        Trigger::Death,
        Trigger::Suicide,
        Trigger::TeamChanged,
        Trigger::RankGiven { rank: None },
        Trigger::RankTaken,
        Trigger::Linked,
        Trigger::Cheat,
        Trigger::ServerStarted,
        Trigger::ServerRestarted,
        Trigger::UpdateWaiting,
        Trigger::Refused,
        Trigger::TeamScore { score: 1 },
        Trigger::TeamScore { score: 100_000 },
        Trigger::PollAnswered { answer: None },
        Trigger::PollAnswered { answer: Some("Capture the Flag".into()) },
        Trigger::PollAnswered { answer: Some("Ünï, {player}: yes".into()) },
        Trigger::VoteGate { subject: None },
        Trigger::VoteGate { subject: Some("kick".into()) },
        Trigger::BotJoin { name: None },
        Trigger::BotJoin { name: Some("DJ1".into()) },
        Trigger::BotJoin { name: Some("DJ 1: ünï, “quoted”".into()) },
        Trigger::BotJoin { name: Some("n".repeat(40)) },
        Trigger::BotLeave { name: None },
        Trigger::BotLeave { name: Some("DJ1".into()) },
        Trigger::PanelPress { panel: None, button: None },
        Trigger::PanelPress { panel: Some("news".into()), button: None },
        Trigger::PanelPress { panel: Some("a-b_9".into()), button: Some("Yes".into()) },
        Trigger::PanelPress { panel: Some("p".repeat(16)), button: Some("Vote: yes, ünï".into()) },
        Trigger::PanelPress { panel: Some("news".into()), button: Some("x".repeat(24)) },
    ];
    for rank in [Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host] {
        out.push(Trigger::RankGiven { rank: Some(rank) });
    }
    for (of, reset) in [(CounterOf::Each(Someone::Player), Reset::Never), (CounterOf::Each(Someone::Killer), Reset::Daily), (CounterOf::Server, Reset::EachGame), (CounterOf::All, Reset::Daily)] {
        for value in [0, 1, -5, i64::MIN, i64::MAX] {
            out.push(Trigger::Counter { counter: counter("kills_today", of, reset), value });
        }
    }
    for state in [None, Some(VoteEnd::Passed), Some(VoteEnd::Failed), Some(VoteEnd::Cancelled)] {
        for subject in [None, Some("kick".to_owned())] {
            out.push(Trigger::VoteEnded { state, subject });
        }
    }
    out
}

fn spans(low: i64, high: i64) -> Vec<Span> {
    vec![Span::at_least(low), Span::at_most(high), Span::between(low, high), Span::between(low, low), Span::between(high, high)]
}

fn conditions() -> Vec<Condition> {
    let mut out = vec![
        Condition::Players { server: None, at_least: 0, at_most: 0 },
        Condition::Players { server: None, at_least: 1, at_most: 128 },
        Condition::Players { server: Some(2), at_least: 128, at_most: 128 },
        Condition::Players { server: Some(3), at_least: 5, at_most: 9 },
        Condition::Players { server: Some(77), at_least: 5, at_most: 9 },
        Condition::Kd { kd: 0.0, kills: 0 },
        Condition::Kd { kd: 100.0, kills: 500 },
        Condition::Kd { kd: 2.46, kills: 10 },
        Condition::Kd { kd: 0.01, kills: 1 },
        Condition::Day { days: vec![Day::Monday, Day::Tuesday, Day::Wednesday, Day::Thursday, Day::Friday, Day::Saturday, Day::Sunday] },
        Condition::Day { days: vec![Day::Sunday] },
        Condition::Time { from: "00:00".into(), to: "23:59".into() },
        Condition::Time { from: "23:00".into(), to: "06:59".into() },
        Condition::FrameRateUnder { fps: 5 },
        Condition::FrameRateUnder { fps: 60 },
        Condition::Map { words: String::new() },
        Condition::Map { words: "Last Resort".into() },
        Condition::Map { words: "x".repeat(40) },
        Condition::Mode { words: "Capture the Flag".into() },
        Condition::TeamsUneven { gap: 1 },
        Condition::TeamsUneven { gap: 127 },
        Condition::AnyOf { conditions: vec![Condition::FirstTime, Condition::Not { condition: Box::new(Condition::Linked) }] },
        Condition::AnyOf {
            conditions: vec![
                Condition::NameIs { name: "John Halo".into() },
                Condition::Muted,
                Condition::Players { server: Some(2), at_least: 1, at_most: 4 },
                Condition::Marked { mark: "kick_voted".into(), whom: Whom::pair(Someone::Player, Someone::Target), here: true },
                Condition::Counter { counter: counter("kills_today", CounterOf::Each(Someone::Player), Reset::Daily), span: Span::at_least(10) },
                Condition::Kills { span: Span::at_least(10) },
                Condition::Date { from: "12-24".into(), to: "12-26".into() },
                Condition::Chance { percent: 50 },
            ],
        },
        Condition::NameIs { name: "John Halo".into() },
        Condition::NameIs { name: "*halo*".into() },
        Condition::NameIs { name: "*Halo".into() },
        Condition::NameIs { name: "Halo*".into() },
        Condition::NameIs { name: "O'Brien \"Q\" 名前".into() },
        Condition::NameIs { name: "n".repeat(40) },
        Condition::NameHas { words: "halo master".into() },
        Condition::NameHas { words: "ünï".into() },
        Condition::PlayerId { ids: vec![hex(1)] },
        Condition::PlayerId { ids: (1..=64).map(hex).collect() },
        Condition::FirstTime,
        Condition::KnownFor { days: 0 },
        Condition::KnownFor { days: 3650 },
        Condition::Linked,
        Condition::Alive,
        Condition::Muted,
        Condition::Chance { percent: 1 },
        Condition::Chance { percent: 99 },
        Condition::Date { from: "02-29".into(), to: "03-01".into() },
        Condition::Date { from: "12-31".into(), to: "01-01".into() },
        Condition::Date { from: "07-04".into(), to: "07-04".into() },
        Condition::Tag { tag: "A".into() },
        Condition::Tag { tag: "AB12".into() },
        Condition::Tag { tag: "ΩΨ".into() },
        Condition::Device { devices: vec!["none".into()] },
        Condition::Device { devices: vec!["a1b2-c3:d4".into(), "none".into()] },
        Condition::NextIs { words: "guardian slayer".into() },
    ];
    for rank in [Rank::Player, Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host] {
        for place in [Place::Any, Place::Here, Place::Others] {
            out.push(Condition::StaffOn { rank, place, on: true });
            out.push(Condition::StaffOn { rank, place, on: false });
        }
        out.push(Condition::PlayerRank { rank, or_above: true });
        out.push(Condition::PlayerRank { rank, or_above: false });
        out.push(Condition::TargetRank { rank, or_above: true });
        out.push(Condition::TargetRank { rank, or_above: false });
    }
    for state in [ServerState::Up, ServerState::Down, ServerState::Full, ServerState::Empty] {
        out.push(Condition::ServerIs { server: 2, state });
        out.push(Condition::ServerIs { server: 3, state });
    }
    let whoms = [
        Whom::one(Someone::Player),
        Whom::one(Someone::Target),
        Whom::one(Someone::Killer),
        Whom::one(Someone::Victim),
        Whom::pair(Someone::Player, Someone::Target),
        Whom::pair(Someone::Target, Someone::Player),
        Whom::pair(Someone::Killer, Someone::Victim),
    ];
    for whom in whoms {
        for mark in ["kick_voted", "here", "x", "a_mark_named_thirty_two_letters_"] {
            out.push(Condition::Marked { mark: mark.into(), whom, here: false });
            out.push(Condition::Marked { mark: mark.into(), whom, here: true });
        }
    }
    for span in spans(1, 1_000_000) {
        out.push(Condition::Visits { span });
    }
    for span in spans(0, 10_000) {
        out.push(Condition::Kills { span });
        out.push(Condition::Deaths { span });
        out.push(Condition::Betrayals { span });
        out.push(Condition::Suicides { span });
    }
    for span in spans(0, 1000) {
        out.push(Condition::Strikes { span });
    }
    for span in [spans(-10, -5), spans(i64::MIN, i64::MAX), spans(-1, 1), spans(0, 0)].concat() {
        out.push(Condition::Counter { counter: counter("kills_today", CounterOf::Each(Someone::Player), Reset::Never), span });
        out.push(Condition::Counter { counter: counter("night", CounterOf::Server, Reset::EachGame), span });
    }
    for phase in PHASES {
        out.push(Condition::Phase { phase: phase.into() });
    }
    for team in TEAMS {
        out.push(Condition::Team { team: team.into() });
        out.push(Condition::TeamSize { team: team.into(), span: Span::between(0, 128) });
        out.push(Condition::Score { team: team.into(), span: Span::at_least(0) });
    }
    for span in spans(0, 100_000) {
        out.push(Condition::Score { team: "gold".into(), span });
        out.push(Condition::ScoreGap { span });
        out.push(Condition::TeamSize { team: "red".into(), span: Span::between(span.least.unwrap_or(0).min(128), span.most.unwrap_or(128).min(128)) });
    }
    // `not` before every kind but another `not`
    let inner: Vec<Condition> = out.iter().filter(|c| !matches!(c, Condition::Not { .. })).cloned().collect();
    for condition in inner {
        out.push(Condition::Not { condition: Box::new(condition) });
    }
    out
}

fn games() -> Vec<Game> {
    let game = |map: &str, mode: Option<&str>| Game { map: map.into(), mode: mode.map(str::to_owned) };
    vec![
        game("Guardian", Some("Slayer")),
        game("Guardian", None),
        game("Last Resort", None),
        game("Last Resort", Some("Capture the Flag")),
        game("Guardian", Some("Capture the Flag")),
        game("Last Resort", Some("Slayer")),
        game("workshop:3850363520/Test Island", Some("Slayer")),
        game("workshop:3850363520/Test Island", None),
        game(&"m".repeat(64), Some(&"Ω".repeat(64))),
    ]
}

fn steps() -> Vec<Step> {
    let long = longest();
    let mut out = vec![
        Step::TellPlayer { text: long.clone() },
        Step::TellPlayer { text: "Hi, {player}: you're on {server} ({players}/{slots}), {count:kills_today} today".into() },
        Step::CancelVote,
        Step::Shuffle,
        Step::Wait { seconds: 1 },
        Step::Wait { seconds: 300 },
        Step::Post { channel: ID.into(), text: long.clone() },
        Step::Post { channel: "999999999999999999".into(), text: "#staff: hi, all".into() },
        Step::Kick { reason: long.clone() },
        Step::Note { text: "seen with the John Halo name, twice: odd".into() },
        Step::Balance,
        Step::Dm { text: long.clone() },
        Step::AllowVote,
        Step::DenyVote { reason: "Not yet ({left} left), sorry: try later".into() },
        Step::PassVote,
        Step::QueueClear,
        Step::Next,
        Step::Replay,
        Step::EndRound,
        Step::EndGame,
        Step::ServerName { text: "{server} ({players}/{slots} on): come in, all".into() },
        Step::MaxPing { ms: Some(20) },
        Step::MaxPing { ms: Some(1000) },
        Step::MaxPing { ms: None },
        Step::TeamCount { teams: 2 },
        Step::TeamCount { teams: 64 },
        Step::Joins { open: true },
        Step::Joins { open: false },
        Step::SaveState,
        Step::SaveForge { name: None },
        Step::SaveForge { name: Some("Night Build (2), it's done!".into()) },
        Step::RestartWhenEmpty,
        Step::RestartAfterGame,
        Step::Poll { seconds: 10, question: "Next one?".into(), answers: vec!["Slayer".into(), "Oddball".into()] },
        Step::Poll { seconds: 300, question: long.clone(), answers: (0..6).map(|n| format!("{n}{}", "a".repeat(79))).collect() },
        Step::Poll { seconds: 60, question: "Which, {player}: this or that?".into(), answers: vec!["Capture the Flag".into(), "Ünï, yes: {map}".into()] },
        Step::PanelHide { id: "news".into() },
        Step::PanelHide { id: "p".repeat(16) },
    ];
    // A panel at its least and its most, every part and its edges, its words odd (colons, braces, unicode)
    let text = |items: &[&str]| items.iter().map(|i| (*i).to_owned()).collect::<Vec<String>>();
    let word = |w: Option<&str>| w.map(str::to_owned);
    #[allow(clippy::too_many_arguments)] // a panel's parts
    fn panel(id: &str, title: &str, lines: Vec<String>, buttons: Vec<String>, progress: Option<String>, slot: Option<String>, color: Option<String>, timeout: Option<u32>) -> Step {
        Step::Panel { id: id.into(), title: title.into(), lines, buttons, progress, slot, color, timeout }
    }
    out.push(panel("news", "Tonight", vec![], vec![], None, None, None, None));
    out.push(panel("a-b_9", "Ünï: {map} on {server}, “quoted”", vec![], vec![], None, None, None, None));
    out.push(panel("x", &"t".repeat(40), vec![], vec![], None, None, None, None));
    out.push(panel(
        &"p".repeat(16),
        "Next: {next}",
        vec!["one: {players}/{slots}".into(), "two, three".into(), "l".repeat(80), "{count:votes} votes".into()],
        vec!["Yes".into(), "No: never".into(), "{player}".into(), "x".repeat(24), "Ünï".into(), "6".into()],
        word(Some("{count:votes}")),
        word(Some("center")),
        word(Some("#33aaff")),
        Some(0),
    ));
    for progress in [None, Some("0"), Some("100"), Some("off"), Some("{count:kills_today}")] {
        for slot in [None, Some("top"), Some("side")] {
            out.push(panel("news", "Title", vec![], vec![], word(progress), word(slot), None, None));
        }
    }
    for color in [None, Some("#000000"), Some("off")] {
        for timeout in [None, Some(0), Some(1), Some(59), Some(60), Some(90), Some(3600), Some(86_400)] {
            out.push(panel("news", "Title", vec![], vec![], None, None, word(color), timeout));
        }
    }
    #[allow(clippy::too_many_arguments)] // a panel's parts
    fn update(id: &str, lines: Vec<String>, buttons: Vec<String>, progress: Option<String>, slot: Option<String>, color: Option<String>, timeout: Option<u32>) -> Step {
        Step::PanelUpdate { id: id.into(), lines, buttons, progress, slot, color, timeout }
    }
    out.push(update("news", vec![], vec![], word(Some("{count:votes}")), None, None, None));
    out.push(update("news", vec![], vec![], word(Some("off")), None, word(Some("off")), None));
    out.push(update("news", text(&["only a line"]), vec![], None, None, None, None));
    out.push(update("news", vec![], text(&["only", "buttons"]), None, None, None, None));
    out.push(update("z", text(&["a: b", "{player}"]), text(&["Yes"]), word(Some("55")), word(Some("top")), word(Some("#ff69b4")), Some(30)));
    out.push(update("news", vec![], vec![], None, None, None, Some(0)));
    for to in [Where::Here, Where::Every, Where::Others, Where::Server(1), Where::Server(2), Where::Server(3), Where::Server(77)] {
        for color in [None, Some("#33aaff".to_owned())] {
            out.push(Step::Say { to, text: long.clone(), color: color.clone() });
            out.push(Step::Say { to, text: "#1: time: {time}, all".into(), color });
        }
        out.push(Step::SayInTurn { to, texts: vec!["one".into()] });
        out.push(Step::SayInTurn { to, texts: vec![long.clone(); TURNS_MOST] });
        out.push(Step::SayRandom { to, texts: vec!["one, two".into(), "three: four".into()] });
        out.push(Step::SayRandom { to, texts: vec![long.clone(); TURNS_MOST] });
    }
    for rank in [Rank::Player, Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host] {
        for place in [Place::Any, Place::Here, Place::Others] {
            out.push(Step::TellStaff { rank, place, text: "look: {player}, now".into() });
        }
    }
    for team in TEAMS {
        out.push(Step::MovePlayer { team: team.into() });
    }
    for seconds in [1, 59, 60, 61, 3600, 86_400, 90_061, LONGEST] {
        out.push(Step::KickFor { seconds, reason: "cool off, {player}: 10 minutes".into() });
        out.push(Step::Mark { mark: "kick_voted".into(), whom: Whom::pair(Someone::Player, Someone::Target), seconds: Some(seconds), here: false });
        out.push(Step::Mark { mark: "here".into(), whom: Whom::one(Someone::Player), seconds: Some(seconds), here: true });
        for silence in [Silence::Voice, Silence::Text, Silence::All] {
            out.push(Step::Mute { silence, seconds: Some(seconds), reason: "x, y: z".into() });
        }
    }
    for silence in [Silence::Voice, Silence::Text, Silence::All] {
        out.push(Step::Mute { silence, seconds: None, reason: long.clone() });
    }
    for voice in Voice::EVERY {
        for on in [true, false] {
            for minutes in [None, Some(1), Some(59), Some(60), Some(1440), Some(10_080)] {
                out.push(Step::Voice { voice, on, minutes });
            }
        }
    }
    for change in [Change::By(0), Change::By(1), Change::By(-1), Change::By(i64::MIN), Change::By(i64::MAX), Change::To(0), Change::To(-3), Change::To(i64::MIN), Change::To(i64::MAX)] {
        for of in [CounterOf::Each(Someone::Player), CounterOf::Each(Someone::Victim), CounterOf::Server, CounterOf::All] {
            out.push(Step::Count { counter: counter("kills_today", of, Reset::Never), change });
        }
        out.push(Step::Count { counter: counter("all", CounterOf::All, Reset::Daily), change });
    }
    for whom in [Whom::one(Someone::Player), Whom::one(Someone::Killer), Whom::pair(Someone::Target, Someone::Player), Whom::pair(Someone::Victim, Someone::Killer)] {
        for mark in ["regulars", "here", "a_mark_named_thirty_two_letters_"] {
            for here in [false, true] {
                out.push(Step::Mark { mark: mark.into(), whom, seconds: None, here });
                out.push(Step::Unmark { mark: mark.into(), whom, here });
            }
        }
    }
    for vote in ["endround", "endgame", "shuffle", "balance", "kick", "playlist"] {
        out.push(Step::StartVote { vote: vote.into() });
    }
    for game in games() {
        out.push(Step::NextMap { game: Some(game.clone()) });
        out.push(Step::QueueAdd { game: game.clone() });
        if game.mode.is_some() {
            out.push(Step::Load { game });
        }
    }
    out.push(Step::NextMap { game: None });
    for (switch, values) in [
        ("gravity", &["10", "500", "off"][..]),
        ("noclip", &["on", "off"]),
        ("walls", &["on", "off"]),
        ("guardians", &["on"]),
        ("respawn", &["off"]),
        ("pause", &["on"]),
        ("freezeai", &["on"]),
        ("sky", &["off", "night_sky-2"]),
        ("atmosphere", &["off", "fog=off", "fog=on rain=heavy_1"]),
    ] {
        for value in values {
            out.push(Step::Forge { switch: switch.into(), value: (*value).into() });
        }
    }
    for weight in [None, Some(0), Some(10)] {
        out.push(Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight });
        out.push(Step::Weight { of: "map".into(), name: "Last Resort 10".into(), mode: None, weight });
        out.push(Step::Weight { of: "gametype".into(), name: "Capture the Flag".into(), mode: None, weight });
        out.push(Step::Weight { of: "game".into(), name: "Guardian".into(), mode: Some("Slayer".into()), weight });
        out.push(Step::Weight { of: "game".into(), name: "Last Resort".into(), mode: Some("Capture the Flag".into()), weight });
        out.push(Step::Weight { of: "game".into(), name: "Guardian".into(), mode: Some("Capture the Flag".into()), weight });
    }
    out
}

/// Each sample, checked: a sample that doesn't check is a mistake here, not a finding.
fn checked<T: std::fmt::Debug + Clone>(samples: Vec<T>, check: impl Fn(T) -> Result<T, String>) -> Vec<T> {
    samples.into_iter().map(|s| check(s.clone()).unwrap_or_else(|why| panic!("a sample that doesn't check: {s:?}: {why}"))).collect()
}

#[test]
fn every_kind_has_a_sample_and_the_lines_list_every_kind() {
    let triggers: BTreeSet<&str> = triggers().iter().map(trigger_case).collect();
    let conditions: BTreeSet<&str> = conditions().iter().map(condition_case).collect();
    let steps: BTreeSet<&str> = steps().iter().map(step_case).collect();
    assert_eq!(triggers, lines::TRIGGERS.iter().copied().collect(), "a WHEN with no sample, or one the lines don't list");
    assert_eq!(conditions, lines::CONDITIONS.iter().copied().collect(), "an ONLY IF with no sample, or one the lines don't list");
    assert_eq!(steps, lines::STEPS.iter().copied().collect(), "a THEN with no sample, or one the lines don't list");
}

#[test]
fn every_trigger_written_as_its_line_reads_back_the_same() {
    let mut wrong = Vec::new();
    for trigger in checked(triggers(), Trigger::checked) {
        let line = lines::trigger_line(&trigger);
        let read = lines::trigger(&line);
        if read.as_ref() != Ok(&trigger) {
            wrong.push(format!("`{line}`: {trigger:?} read back as {read:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_condition_written_as_its_lines_reads_back_the_same_alone_and_among_others() {
    with(|names| {
        let mut wrong = Vec::new();
        for condition in checked(conditions(), Condition::checked) {
            let written = lines::condition_line(&condition, names);
            // As an editor reads a box of them: the lines, with another before and after
            let boxed = format!("muted\n{written}\nalive");
            let read = lines::conditions(&boxed, names);
            if read != Ok(vec![Condition::Muted, condition.clone(), Condition::Alive]) {
                wrong.push(format!("`{written}`: {condition:?} read back as {read:?}"));
            }
            // One line alone (an any_of's lines are one line only as `any_of a || b`)
            if !written.contains('\n') {
                let read = lines::condition(&written, names);
                if read.as_ref() != Ok(&condition) {
                    wrong.push(format!("`{written}` alone: {condition:?} read back as {read:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

#[test]
fn every_step_written_as_its_line_reads_back_the_same_in_then_and_in_otherwise() {
    with(|names| {
        let mut wrong = Vec::new();
        for step in checked(steps(), Step::checked) {
            let line = lines::step_line(&step, names);
            let read = lines::step(&line, names);
            if read.as_ref() != Ok(&step) {
                wrong.push(format!("`{line}`: {step:?} read back as {read:?}"));
            }
            let otherwise = lines::otherwise_line(&step, names);
            if lines::then_and_otherwise(&format!("balance\n{otherwise}"), names) != Ok((vec![Step::Balance], vec![step.clone()])) {
                wrong.push(format!("`{otherwise}` among THEN's lines"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

/// A rule at its most (8 conditions, an any_of of 8 among them, 8 steps, 8 OTHERWISE steps, every limit), written as
/// its lines and read back as Discord's form and `edit` read them.
fn read_from_lines(rule: &EventRule, names: &Names<'_>) -> EventRule {
    let only_if: Vec<String> = rule.only_if.iter().map(|c| lines::condition_line(c, names)).collect();
    let then: Vec<String> = rule.then.iter().map(|s| lines::step_line(s, names)).chain(rule.otherwise.iter().map(|s| lines::otherwise_line(s, names))).collect();
    let mut read = EventRule::new(&rule.name, lines::trigger(&lines::trigger_line(&rule.when)).unwrap(), Vec::new());
    read.id = rule.id;
    read.on = rule.on;
    read.only_if = lines::conditions(&only_if.join("\n"), names).unwrap_or_else(|why| panic!("{}: {why}", only_if.join("\n")));
    (read.then, read.otherwise) = lines::then_and_otherwise(&then.join("\n"), names).unwrap_or_else(|why| panic!("{}: {why}", then.join("\n")));
    lines::limits(&lines::limits_line(rule), &mut read).unwrap();
    read.servers = lines::servers(&lines::servers_line(&rule.servers, names), names).unwrap();
    read
}

#[test]
fn a_rule_at_its_most_reads_back_from_its_lines_the_same() {
    with(|names| {
        let long = longest();
        let mut rule = EventRule::new("A rule at its most, named with “quotes”, commas, and ünïcödé: 80 characters long", Trigger::Vote { subject: Some("kick".into()) }, Vec::new());
        rule.only_if = conditions().into_iter().filter(|c| matches!(c, Condition::AnyOf { conditions } if conditions.len() == 8)).chain(conditions().into_iter().filter(|c| !matches!(c, Condition::AnyOf { .. }) && c.reads().iter().all(|s| matches!(s, Someone::Player | Someone::Target))).take(7)).collect();
        rule.then = vec![Step::SayInTurn { to: Where::Server(2), texts: vec![long.clone(); TURNS_MOST] }; 8];
        rule.otherwise = vec![Step::Poll { seconds: 300, question: long.clone(), answers: (0..6).map(|n| format!("{n}{}", "a".repeat(79))).collect() }; 8];
        rule.cooldown = 86_400;
        rule.per_hour = 0;
        rule.zone = Some("America/Argentina/Buenos_Aires".into());
        rule.servers = Scope::Some(vec![1, 2, 3]);
        let rule = rule.checked().unwrap();
        assert_eq!((rule.only_if.len(), rule.then.len(), rule.otherwise.len()), (8, 8, 8));
        assert_eq!(read_from_lines(&rule, names), rule);
        let mut live = EventRule::new("Live", Trigger::Every { minutes: 30 }, vec![Step::ServerName { text: "x".into() }]);
        for (per_hour, reset) in [(1, true), (600, false)] {
            live.per_hour = per_hour;
            live.reset_at_restart = reset;
            assert_eq!(read_from_lines(&live, names), live);
        }
        // Where it runs, every way it can be
        for servers in [Scope::Every, Scope::Some(vec![2]), Scope::Some(vec![1, 2, 3, 77]), Scope::Some(Vec::new())] {
            assert_eq!(lines::servers(&lines::servers_line(&servers, names), names), Ok(servers.clone()), "{}", lines::servers_line(&servers, names));
        }
    });
}

#[test]
fn every_template_reads_back_and_round_trips_through_its_lines_and_checks() {
    with(|names| {
        for template in &TEMPLATES {
            let rule = template.rule(template.posts().then_some(ID));
            let checked = rule.clone().checked().unwrap_or_else(|why| panic!("{}: {why}", template.key));
            assert_eq!(checked, rule, "{}: a template is kept as it's written", template.key);
            assert!(checked.refused_as_kept().is_none(), "{}", template.key);
            assert_eq!(read_from_lines(&rule, names), rule, "{}", template.key);
            let words = read::read_back(&rule, names);
            assert_eq!(words.iter().filter(|l| l.starts_with("THEN ") || l.starts_with("AND THEN ")).count(), rule.then.len(), "{}: {words:?}", template.key);
            assert_eq!(words.iter().filter(|l| l.starts_with("OTHERWISE ") || l.starts_with("AND OTHERWISE ")).count(), rule.otherwise.len(), "{}: {words:?}", template.key);
            assert_eq!(rule.on, template.starts_on && !template.starts_off(), "{}", template.key);
            assert_eq!(template.starts_off(), !template.starts_on || rule.starts_off(), "{}", template.key);
        }
    });
}

/// Two blocks of one kind that do different things never read back in the same words: a value that changes what a
/// rule does is always said.
#[test]
fn every_value_that_changes_what_a_block_does_is_said_in_its_words() {
    with(|names| {
        let mut wrong = Vec::new();
        let mut seen: Vec<(&str, String, String)> = Vec::new();
        let mut note = |kind: &'static str, words: String, block: String| {
            if let Some((_, _, other)) = seen.iter().find(|(k, said, other)| *k == kind && *said == words && *other != block) {
                wrong.push(format!("“{words}” says both {other} and {block}"));
            }
            seen.push((kind, words, block));
        };
        for trigger in checked(triggers(), Trigger::checked) {
            note(trigger_case(&trigger), read::when(&trigger), format!("{trigger:?}"));
        }
        for condition in checked(conditions(), Condition::checked) {
            note(condition_case(&condition), read::only_if(&condition, names), format!("{condition:?}"));
        }
        for step in checked(steps(), Step::checked) {
            note(step_case(&step), read::then(&step, names), format!("{step:?}"));
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

/// What the lines can't write is refused as a rule is kept (never as one kept before is read: it stays in force): a
/// message of a `say_in_turn` or a `say_random`, or a poll's question, holding the `||` that parts them on a line (only
/// the window could make one), and a chat word with the comma that parts them.
#[test]
fn what_its_lines_cant_write_is_refused_as_a_rule_is_kept() {
    with(|names| {
        let saying = |step: Step| EventRule::new("x", Trigger::Join, vec![step]);
        for (rule, why) in [
            (saying(Step::SayInTurn { to: Where::Here, texts: vec!["one || two".into()] }), "||"),
            (saying(Step::SayRandom { to: Where::Every, texts: vec!["a".into(), "b||c".into()] }), "||"),
            (saying(Step::Poll { seconds: 60, question: "This || that?".into(), answers: vec!["A".into(), "B".into()] }), "||"),
            (EventRule::new("x", Trigger::Chat { words: vec!["good, game".into()], channel: None }, vec![Step::Balance]), "comma"),
        ] {
            let rule = rule.checked().expect("it checks: rules kept before stay in force");
            let refused = rule.refused_as_kept().unwrap_or_else(|| panic!("kept, but its lines read back otherwise: {:?}", read_from_lines(&rule, names)));
            assert!(refused.contains(why), "{refused}");
        }
        // A single | is fine: it's no separator
        let rule = saying(Step::SayRandom { to: Where::Here, texts: vec!["a | b".into(), "c".into()] }).checked().unwrap();
        assert!(rule.refused_as_kept().is_none());
        assert_eq!(read_from_lines(&rule, names), rule);
    });
}

#[test]
fn the_words_for_otherwise_counters_and_the_most_an_hour_read_right() {
    with(|names| {
        // OTHERWISE runs when a condition fails: with none, it never does, and the words say so
        let mut rule = EventRule::new("x", Trigger::Join, vec![Step::Balance]);
        rule.otherwise = vec![Step::Shuffle];
        let words = read::read_back(&rule, names);
        assert!(words.iter().any(|l| l.contains("never") && l.contains("OTHERWISE")), "{words:?}");
        rule.only_if = vec![Condition::Muted];
        assert!(!read::read_back(&rule, names).iter().any(|l| l.contains("never")), "with a condition, it can run");
        // A counter for everything is said as one
        let all = Step::Count { counter: counter("games", CounterOf::All, Reset::Never), change: Change::By(1) };
        assert_eq!(read::then(&all, names), "add 1 to the counter games (one for everything)");
        // The most an hour: none written as none, and read as none or 0
        let mut none = EventRule::new("x", Trigger::Join, vec![Step::Balance]);
        none.per_hour = 0;
        assert_eq!(lines::limits_line(&none), "cooldown 0, per_hour none, zone local");
        for line in ["per_hour none", "per_hour 0"] {
            let mut read = EventRule::new("x", Trigger::Join, vec![Step::Balance]);
            lines::limits(line, &mut read).unwrap();
            assert_eq!(read.per_hour, 0, "{line}");
        }
    });
}

#[test]
fn a_templates_picked_channel_reaches_its_otherwise_posts_too() {
    // No template posts from OTHERWISE yet: this is the shape one would have
    let template = TEMPLATES.iter().find(|t| t.key == "kick-vote-to-staff").unwrap();
    let rule = template.rule(Some(ID));
    assert!(rule.then.iter().any(|s| matches!(s, Step::Post { channel, .. } if channel == ID)));
    let mut with_otherwise = rule.clone();
    with_otherwise.otherwise = vec![Step::Post { channel: String::new(), text: "x".into() }];
    assert!(vergil::event_rules::templates::posts_in(&with_otherwise));
    let filled = vergil::event_rules::templates::with_channel(with_otherwise, Some(ID));
    assert!(filled.otherwise.iter().all(|s| matches!(s, Step::Post { channel, .. } if channel == ID)), "{:?}", filled.otherwise);
}
