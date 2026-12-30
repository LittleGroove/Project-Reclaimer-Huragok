//! The event rules' editor in the window (E9 stage 6; D10): on the Moderation page, every rule read back in words, on
//! and off, up and down, edited in plain forms (WHEN, ONLY IF, THEN, OTHERWISE, where it runs, its limits), made from
//! scratch or from a template, removed after a yes, and **tried** on a server: what each step would say or do, nothing
//! sent, then **Send it once** as a test run. Under the rules, the marks and counters they keep, a mark lifted after a
//! yes. Every change is the same request `huragok event-rules` and Discord's editor send ([`vergil::RuleEdit`]), over
//! the local connection, the host's. The look is the window's own.
//!
//! The form's layout (the host saw it jumbled, 26 December 2026): WHEN, each condition and each step on two lines. The
//! first holds its number, its kind's drop-down and its buttons, which line up in every block ([`head`]); under it,
//! indented, come that kind's fields, each label kept with its field so a wrap moves them together ([`together`]: the
//! field helpers here, [`number`], [`pick`], [`entry`], [`read_entry`] and those made of them, all keep it). A kind's
//! fields go in its arm of [`trigger_fields`], [`condition_fields`] or [`step_fields`], through those helpers.
//!
//! Blocks inside blocks keep the same rules: a `not`'s condition is a line of its own under it ("not", its kind), with
//! its fields under that; an `any_of`'s alternatives are lines "or 1", "or 2"…, each with its kind, its Remove and its
//! fields, then "Add an alternative". Their kinds' drop-downs line up at each depth, and every block's buttons, at any
//! depth, line up with every other's.
//!
//! What's read from text (a range as `10-`, a time as `10m`, a count's change as `+1`, a list of words or IDs) is kept
//! as typed beside the rule ([`RuleDraft::typed`]) and read each time it changes: the rule takes what it reads as, and
//! while it doesn't read, the field's text is red, why is said under the read-back, and the rule can't be saved.

use std::collections::BTreeMap;
use std::hash::Hash;

use eframe::egui::{self, Align, Layout, RichText, Ui};
use service::ipc::Request;
use vergil::event_rules::parts::{seconds_of, seconds_word};
use vergil::event_rules::{
    self as er, Change, Condition, Counter, CounterOf, Day, EventRule, Game, Names, Place, Reset, ServerState, Silence, Someone, Span, Step, Trigger, Voice, VoteEnd, Where, Whom,
    play, templates,
};
use vergil::{Rank, RuleEdit, RulesView, Tried};

use crate::editors::{ask_first, capital, combo, field, green, red};
use crate::{Asked, Gui, look};

/// The key the editor's answers show under.
pub(crate) const KEY: &str = "events";

/// The rule being written: a new one (`id` 0) or one by its id, as a whole rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleDraft {
    /// The rule as it stands in the form.
    pub rule: EventRule,
    /// The medals a medal trigger names, as typed (none: any).
    pub medals: String,
    /// What's typed into the fields read from text (a range, a time, a count's change, a list of words or IDs), by
    /// the field's place in the rule and its label (`if2/Kills`, `if0o1n/IDs`, `else1/For`: see [`Fx::path`]). Kept as
    /// typed, so a half-typed one isn't written over as it's read, and one that doesn't read yet stays to say why. A
    /// field never typed into shows the rule's own value. Kept with its block as blocks move or go ([`rekey`]).
    pub typed: BTreeMap<String, String>,
}

/// What the editor holds between frames.
#[derive(Clone, Debug, Default)]
pub struct Editing {
    /// The rule being written.
    pub draft: Option<RuleDraft>,
    /// The template picked to start from.
    pub template: String,
    /// The server each rule is to be tried on, by rule.
    pub try_on: std::collections::HashMap<i64, i64>,
    /// The last dry run, shown until it's sent or closed.
    pub tried: Option<Tried>,
}

/// The triggers as the form offers them: kind, and what it is in a few words. The first ones are the first round's,
/// in their old order (a drop-down shows its first few without scrolling).
const TRIGGERS: [(&str, &str); 44] = [
    ("join", "a player joins"),
    ("leave", "a player leaves"),
    ("medal", "a player earns a medal"),
    ("first_kill", "the first kill of a game"),
    ("kills_reached", "a player reaches so many kills"),
    ("betrayal", "a player kills a teammate"),
    ("vote", "a player calls a vote"),
    ("game_start", "a game starts"),
    ("game_end", "a game ends"),
    ("ballot", "the vote on what's next opens"),
    ("frame_rate_under", "the frame rate falls under"),
    ("frame_rate_back", "the frame rate is back to"),
    ("down", "the server is down a while"),
    ("back", "the server is back after an outage"),
    ("full", "the server fills up"),
    ("empty", "the last player leaves"),
    ("players_up_to", "the count reaches"),
    ("players_under", "the count falls under"),
    ("every", "every so many minutes"),
    ("at", "at set times"),
    ("first_join", "a player joins for the first time ever"),
    ("back_after", "a player is back after days away"),
    ("new_name", "a player joins under a new name"),
    ("on_for", "a player has been on so long"),
    ("chat", "a player says certain words"),
    ("death", "a player dies"),
    ("suicide", "a player dies by their own hand"),
    ("team_changed", "a player's team changes"),
    ("rank_given", "a player is given a rank"),
    ("rank_taken", "a player's rank is taken"),
    ("linked", "a player links their Discord"),
    ("cheat", "the anti-cheat reports a player"),
    ("counter", "a counter reaches a number"),
    ("server_started", "the server is started"),
    ("server_restarted", "the server is restarted on purpose"),
    ("update_waiting", "an update waits for the game's end"),
    ("vote_ended", "a vote ends"),
    ("refused", "the server turns a player away"),
    ("team_score", "a team's score reaches"),
    ("poll_answered", "a poll is decided"),
    ("vote_gate", "a vote call waits at the vote gate"),
    ("bot_join", "a bot joins the server's chat"),
    ("bot_leave", "a bot leaves the server's chat"),
    ("panel_press", "a player presses a panel's button"),
];

/// The conditions as the form offers them (`staff_off` is `staff_on`'s "nobody").
const CONDITIONS: [(&str, &str); 40] = [
    ("players", "so many players are on"),
    ("staff_on", "staff are on (or aren't)"),
    ("player_rank", "the player has a rank"),
    ("kd", "the player's kills for each death"),
    ("day", "it's one of these days"),
    ("time", "it's between two times"),
    ("frame_rate_under", "the frame rate is under"),
    ("map", "the map's name has"),
    ("mode", "the game type's name has"),
    ("server_is", "a server is up, down, full or empty"),
    ("teams_uneven", "the teams are uneven"),
    ("name_is", "the player's name is"),
    ("name_has", "the player's name has the words"),
    ("player_id", "the player is one of these IDs"),
    ("first_time", "it's the player's first visit"),
    ("visits", "the player's visits"),
    ("known_for", "the player was first seen long ago"),
    ("linked", "the player has linked their Discord"),
    ("team", "the player is on a team"),
    ("alive", "the player is alive"),
    ("kills", "the player's kills this game"),
    ("deaths", "the player's deaths this game"),
    ("betrayals", "the player's betrayals this game"),
    ("suicides", "the player's suicides this game"),
    ("muted", "the player is muted here"),
    ("strikes", "the player's strikes in force"),
    ("target_rank", "the vote's target has a rank"),
    ("marked", "someone has a mark"),
    ("counter", "a counter is in a range"),
    ("chance", "a chance comes up"),
    ("date", "it's between two dates"),
    ("phase", "the server's phase is"),
    ("team_size", "a team has so many players"),
    ("tag", "the player's service tag is"),
    ("device", "the player's device is"),
    ("score", "a team's score is"),
    ("score_gap", "the leading team is ahead by"),
    ("next_is", "the next game has"),
    ("not", "not: a condition doesn't hold"),
    ("any_of", "any of several holds (or)"),
];

const STEPS: [(&str, &str); 46] = [
    ("say", "say to everyone"),
    ("say_in_turn", "say the next of several, in turn"),
    ("tell_player", "tell the player, privately"),
    ("tell_staff", "tell the staff, privately"),
    ("post", "post to Discord"),
    ("wait", "wait"),
    ("shuffle", "shuffle the teams"),
    ("move_player", "move the player to a team"),
    ("cancel_vote", "cancel the vote"),
    ("say_random", "say one of several, at random"),
    ("note", "note on the player's record"),
    ("kick", "kick the player (they may come back)"),
    ("kick_for", "kick the player for a while"),
    ("mute", "mute the player"),
    ("balance", "balance the teams once"),
    ("voice", "switch a voice key"),
    ("count", "change a counter"),
    ("mark", "mark someone"),
    ("unmark", "take a mark off"),
    ("poll", "open a poll"),
    ("dm", "message the player on Discord"),
    ("allow_vote", "let the call through the gate"),
    ("deny_vote", "turn the call down at the gate"),
    ("start_vote", "call a vote"),
    ("pass_vote", "pass the vote"),
    ("next_map", "set the next game"),
    ("queue_add", "queue a game"),
    ("queue_clear", "clear the queue"),
    ("load", "play a game now"),
    ("next", "play the rotation's next now"),
    ("replay", "play this game again"),
    ("end_round", "end the round"),
    ("end_game", "end the game"),
    ("forge", "switch a Forge setting"),
    ("server_name", "rename the server (live)"),
    ("max_ping", "set the ping limit (live)"),
    ("team_count", "set how many teams (live)"),
    ("joins", "open or close joins (live)"),
    ("weight", "weigh a ballot entry (live)"),
    ("save_state", "save the server's state"),
    ("save_forge", "save the Forge map"),
    ("restart_when_empty", "restart once nobody is on"),
    ("restart_after_game", "restart after this game"),
    ("panel", "show a panel on every screen"),
    ("panel_update", "change a panel"),
    ("panel_hide", "hide a panel"),
];

const RANKS: [Rank; 6] = [Rank::Member, Rank::Probationary, Rank::Moderator, Rank::Admin, Rank::Faculty, Rank::Host];

fn label_of(table: &[(&'static str, &'static str)], kind: &str) -> &'static str {
    table.iter().find(|(k, _)| *k == kind).map_or("?", |(_, label)| label)
}

/// A counter to start from: unnamed (its name is the maker's to give), the player's, never back to 0.
fn new_counter() -> Counter {
    Counter { name: String::new(), of: CounterOf::Each(Someone::Player), reset: Reset::Never }
}

/// A trigger of a kind, with fields to start from.
fn trigger_of(kind: &str) -> Trigger {
    match kind {
        "leave" => Trigger::Leave,
        "medal" => Trigger::Medal { medals: Vec::new() },
        "first_kill" => Trigger::FirstKill,
        "kills_reached" => Trigger::KillsReached { kills: 25 },
        "betrayal" => Trigger::Betrayal,
        "vote" => Trigger::Vote { subject: None },
        "game_start" => Trigger::GameStart,
        "game_end" => Trigger::GameEnd,
        "ballot" => Trigger::Ballot,
        "frame_rate_under" => Trigger::FrameRateUnder { fps: 30 },
        "frame_rate_back" => Trigger::FrameRateBack { fps: 55 },
        "down" => Trigger::Down { seconds: 120 },
        "back" => Trigger::Back,
        "full" => Trigger::Full,
        "empty" => Trigger::Empty,
        "players_up_to" => Trigger::PlayersUpTo { players: 8 },
        "players_under" => Trigger::PlayersUnder { players: 3 },
        "every" => Trigger::Every { minutes: 30 },
        "at" => Trigger::At { clock: "0 20 * * 5".into() },
        "first_join" => Trigger::FirstJoin,
        "back_after" => Trigger::BackAfter { days: 30 },
        "new_name" => Trigger::NewName,
        "on_for" => Trigger::OnFor { minutes: 60 },
        "chat" => Trigger::Chat { words: vec!["gg".into()], channel: None },
        "death" => Trigger::Death,
        "suicide" => Trigger::Suicide,
        "team_changed" => Trigger::TeamChanged,
        "rank_given" => Trigger::RankGiven { rank: None },
        "rank_taken" => Trigger::RankTaken,
        "linked" => Trigger::Linked,
        "cheat" => Trigger::Cheat,
        "counter" => Trigger::Counter { counter: new_counter(), value: 10 },
        "server_started" => Trigger::ServerStarted,
        "server_restarted" => Trigger::ServerRestarted,
        "update_waiting" => Trigger::UpdateWaiting,
        "vote_ended" => Trigger::VoteEnded { state: None, subject: None },
        "refused" => Trigger::Refused,
        "team_score" => Trigger::TeamScore { score: 50 },
        "poll_answered" => Trigger::PollAnswered { answer: None },
        "vote_gate" => Trigger::VoteGate { subject: Some("kick".into()) },
        "bot_join" => Trigger::BotJoin { name: None },
        "bot_leave" => Trigger::BotLeave { name: None },
        "panel_press" => Trigger::PanelPress { panel: None, button: None },
        _ => Trigger::Join,
    }
}

fn condition_of(kind: &str, first_server: i64) -> Condition {
    match kind {
        "staff_on" => Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: true },
        "player_rank" => Condition::PlayerRank { rank: Rank::Member, or_above: true },
        "kd" => Condition::Kd { kd: 2.0, kills: 10 },
        "day" => Condition::Day { days: vec![Day::Saturday, Day::Sunday] },
        "time" => Condition::Time { from: "18:00".into(), to: "23:59".into() },
        "frame_rate_under" => Condition::FrameRateUnder { fps: 40 },
        "map" => Condition::Map { words: String::new() },
        "mode" => Condition::Mode { words: String::new() },
        "server_is" => Condition::ServerIs { server: first_server, state: ServerState::Up },
        "teams_uneven" => Condition::TeamsUneven { gap: 2 },
        "name_is" => Condition::NameIs { name: String::new() },
        "name_has" => Condition::NameHas { words: String::new() },
        "player_id" => Condition::PlayerId { ids: Vec::new() },
        "first_time" => Condition::FirstTime,
        "visits" => Condition::Visits { span: Span::at_least(10) },
        "known_for" => Condition::KnownFor { days: 30 },
        "linked" => Condition::Linked,
        "team" => Condition::Team { team: "red".into() },
        "alive" => Condition::Alive,
        "kills" => Condition::Kills { span: Span::at_least(10) },
        "deaths" => Condition::Deaths { span: Span::at_least(10) },
        "betrayals" => Condition::Betrayals { span: Span::at_least(3) },
        "suicides" => Condition::Suicides { span: Span::at_least(3) },
        "muted" => Condition::Muted,
        "strikes" => Condition::Strikes { span: Span::at_least(1) },
        "target_rank" => Condition::TargetRank { rank: Rank::Member, or_above: true },
        "marked" => Condition::Marked { mark: String::new(), whom: Whom::one(Someone::Player), here: false },
        "counter" => Condition::Counter { counter: new_counter(), span: Span::at_least(10) },
        "chance" => Condition::Chance { percent: 25 },
        "date" => Condition::Date { from: "12-24".into(), to: "12-26".into() },
        "phase" => Condition::Phase { phase: "lobby".into() },
        "team_size" => Condition::TeamSize { team: "red".into(), span: Span::at_least(4) },
        "tag" => Condition::Tag { tag: String::new() },
        "device" => Condition::Device { devices: Vec::new() },
        "score" => Condition::Score { team: "red".into(), span: Span::at_least(50) },
        "score_gap" => Condition::ScoreGap { span: Span::at_least(10) },
        "next_is" => Condition::NextIs { words: String::new() },
        // The plan's own example: not player_id <the real one's ID>
        "not" => Condition::Not { condition: Box::new(Condition::PlayerId { ids: Vec::new() }) },
        // Two alternatives, the fewest: each as a new condition starts
        "any_of" => Condition::AnyOf { conditions: vec![condition_of("players", first_server), condition_of("players", first_server)] },
        _ => Condition::Players { server: None, at_least: 1, at_most: 128 },
    }
}

fn step_of(kind: &str, first_channel: &str) -> Step {
    match kind {
        "say_in_turn" => Step::SayInTurn { to: Where::Here, texts: vec![String::new()] },
        "tell_player" => Step::TellPlayer { text: String::new() },
        "tell_staff" => Step::TellStaff { rank: Rank::Moderator, place: Place::Any, text: String::new() },
        "post" => Step::Post { channel: first_channel.to_owned(), text: String::new() },
        "wait" => Step::Wait { seconds: 10 },
        "shuffle" => Step::Shuffle,
        "move_player" => Step::MovePlayer { team: "blue".into() },
        "cancel_vote" => Step::CancelVote,
        "say_random" => Step::SayRandom { to: Where::Here, texts: vec![String::new()] },
        "note" => Step::Note { text: String::new() },
        "kick" => Step::Kick { reason: String::new() },
        "kick_for" => Step::KickFor { seconds: 600, reason: String::new() },
        "mute" => Step::Mute { silence: Silence::Voice, seconds: Some(600), reason: String::new() },
        "balance" => Step::Balance,
        "voice" => Step::Voice { voice: Voice::Global, on: false, minutes: Some(10) },
        "count" => Step::Count { counter: new_counter(), change: Change::By(1) },
        "mark" => Step::Mark { mark: String::new(), whom: Whom::one(Someone::Player), seconds: Some(3600), here: false },
        "unmark" => Step::Unmark { mark: String::new(), whom: Whom::one(Someone::Player), here: false },
        "poll" => Step::Poll { seconds: 60, question: String::new(), answers: vec![String::new(), String::new()] },
        "dm" => Step::Dm { text: String::new() },
        "allow_vote" => Step::AllowVote,
        "deny_vote" => Step::DenyVote { reason: String::new() },
        "start_vote" => Step::StartVote { vote: "endround".into() },
        "pass_vote" => Step::PassVote,
        "next_map" => Step::NextMap { game: Some(guardian_slayer()) },
        "queue_add" => Step::QueueAdd { game: guardian_slayer() },
        "queue_clear" => Step::QueueClear,
        "load" => Step::Load { game: guardian_slayer() },
        "next" => Step::Next,
        "replay" => Step::Replay,
        "end_round" => Step::EndRound,
        "end_game" => Step::EndGame,
        "forge" => Step::Forge { switch: "gravity".into(), value: "50".into() },
        "server_name" => Step::ServerName { text: String::new() },
        "max_ping" => Step::MaxPing { ms: Some(150) },
        "team_count" => Step::TeamCount { teams: 2 },
        "joins" => Step::Joins { open: false },
        "weight" => Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight: Some(5) },
        "save_state" => Step::SaveState,
        "save_forge" => Step::SaveForge { name: None },
        "restart_when_empty" => Step::RestartWhenEmpty,
        "restart_after_game" => Step::RestartAfterGame,
        "panel" => Step::Panel { id: "news".into(), title: String::new(), lines: Vec::new(), buttons: Vec::new(), progress: None, slot: None, color: None, timeout: None },
        "panel_update" => Step::PanelUpdate { id: "news".into(), lines: Vec::new(), buttons: Vec::new(), progress: None, slot: None, color: None, timeout: None },
        "panel_hide" => Step::PanelHide { id: "news".into() },
        _ => Step::Say { to: Where::Here, text: String::new(), color: None },
    }
}

/// A game to start from: Slayer on Guardian.
fn guardian_slayer() -> Game {
    Game { map: "Guardian".into(), mode: Some("Slayer".into()) }
}

/// A game's fields: its map, and its mode (`mode_hint` says what an empty one is).
fn game_fields(ui: &mut Ui, game: &mut Game, mode_hint: &str) {
    entry(ui, "Map", &mut game.map, "Guardian", 160.0);
    let mut mode = game.mode.clone().unwrap_or_default();
    entry(ui, "Mode", &mut mode, mode_hint, 160.0);
    game.mode = (!mode.trim().is_empty()).then_some(mode);
}

/// An optional word as a text field: empty is none.
fn optional_entry(ui: &mut Ui, label: &str, value: &mut Option<String>, hint: &str, width: f32) {
    let mut typed = value.clone().unwrap_or_default();
    entry(ui, label, &mut typed, hint, width);
    *value = (!typed.trim().is_empty()).then_some(typed);
}

/// Whether a condition holds others (`not`, `any_of`): its fields are lines of their own, not one wrapping row.
fn nests(condition: &Condition) -> bool {
    matches!(condition, Condition::Not { .. } | Condition::AnyOf { .. })
}

/// What a block's fields are drawn with: the servers and channels to pick from, what's typed beside the rule, the
/// problems with it, where the blocks' drop-downs and buttons go, and the block's place.
struct Fx<'a> {
    servers: &'a [(i64, String)],
    channels: &'a [(String, String)],
    /// The first server, for a condition that names one as it starts.
    first_server: i64,
    /// [`RuleDraft::typed`].
    typed: &'a mut BTreeMap<String, String>,
    /// What's typed that doesn't read, each named by its block: "ONLY IF, condition 3: kills is a number or a range…".
    unread: &'a mut Vec<String>,
    /// Where the drop-downs and buttons went last frame, and this frame's, measured as they're drawn ([`head`]).
    was: Lined,
    now: &'a mut Lined,
    /// The block's place, unique in the rule: `when`, `if2` (condition 3), `if2o0` (its first alternative), `if2n` (a
    /// `not`'s condition), `then1` (step 2), `else0` (OTHERWISE's first).
    path: String,
    /// The block named, as a problem with it is said ("ONLY IF, condition 3, or 1").
    named: String,
    /// How deep it is: 0 for WHEN, a condition or a step; 1 within a `not` or an `any_of`; and so on.
    depth: usize,
}

impl Fx<'_> {
    /// A block within this one (or, from the form's own, a block of the form): its path and name added to this one's.
    fn within(&mut self, path: &str, named: &str) -> Fx<'_> {
        let deeper = !self.path.is_empty();
        Fx {
            servers: self.servers,
            channels: self.channels,
            first_server: self.first_server,
            typed: &mut *self.typed,
            unread: &mut *self.unread,
            was: self.was,
            now: &mut *self.now,
            path: format!("{}{path}", self.path),
            named: if self.named.is_empty() { named.to_owned() } else { format!("{}, {named}", self.named) },
            depth: self.depth + usize::from(deeper),
        }
    }

    fn lined(&mut self) -> (Lined, &mut Lined) {
        (self.was, &mut *self.now)
    }
}

/// A block's number and the rest of its key in [`RuleDraft::typed`], for a key in the list starting `list` (`if`,
/// `then`, `if2o`).
fn block_of<'k>(key: &'k str, list: &str) -> Option<(usize, &'k str)> {
    let rest = key.strip_prefix(list)?;
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    Some((rest[..digits].parse().ok()?, &rest[digits..]))
}

/// What's typed for a list's blocks, kept with them as they move: `moved` gives each block's new number (none: it's
/// gone, or changed kind, and what was typed for it with it).
fn rekey(typed: &mut BTreeMap<String, String>, list: &str, moved: impl Fn(usize) -> Option<usize>) {
    for (key, text) in std::mem::take(typed) {
        match block_of(&key, list) {
            Some((at, rest)) => {
                if let Some(to) = moved(at) {
                    typed.insert(format!("{list}{to}{rest}"), text);
                }
            }
            None => {
                typed.insert(key, text);
            }
        }
    }
}

/// The new number of each block after the one at `gone` is removed.
fn closed_up(gone: usize) -> impl Fn(usize) -> Option<usize> {
    move |at| match at.cmp(&gone) {
        std::cmp::Ordering::Less => Some(at),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(at - 1),
    }
}

/// What a label and its field took last frame (see [`together`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Took {
    /// Their width, label, gap and field.
    width: f32,
    /// The row's width when the field had to shrink to it (a message box wider than the window), so it's measured
    /// again once a row is wider.
    squeezed: Option<f32>,
}

/// A label and its field kept together on one line: a wrapping row moves both to the next line, never one without the
/// other. The row has to know their width before placing them, so it's the width they took last frame, kept by `key`
/// (the label: unique in its block); the first time, the whole row's, and the frame is drawn again at once with the
/// width measured.
fn together<R>(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.scope_id().with(("together", key));
    // A wrapping row's whole width (a row that doesn't wrap: what's left of it)
    let row = ui.available_size().x.max(0.0);
    let took: Option<Took> = ui.data(|d| d.get_temp(id));
    let width = match took {
        Some(took) if took.squeezed.is_none_or(|at| at >= row - 0.5) => took.width.min(row),
        _ => row,
    };
    let shown = ui.allocate_ui_with_layout(egui::vec2(width, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), add);
    let used = shown.response.rect.width();
    let now = if took.is_none() || width >= row - 0.5 {
        // Given the whole row: their own width, or the row's if the field shrank to fit it
        Some(Took { width: used, squeezed: (used >= width - 0.5).then_some(width) })
    } else if (used - width).abs() > 0.5 {
        // Grown or shrunk since (a longer name picked, a number with more digits)
        Some(Took { width: used, squeezed: None })
    } else {
        took
    };
    if now != took
        && let Some(now) = now
    {
        ui.data_mut(|d| d.insert_temp(id, now));
        // Drawn again in this frame, or (at egui's most passes) the next
        ui.ctx().request_discard("an event rule's field measured");
        ui.ctx().request_repaint();
    }
    shown.inner
}

/// A number with its label before it, read by that label, kept together. Its range is where it's dragged to; a value
/// the rule already holds outside it is left as it is (egui would bring it into the range just by showing it, and the
/// rule would be saved changed: the editors' audit, 29 December 2026, a counter's number past a billion), for the
/// rule's own check to say what's wrong with it.
fn number<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut N, range: std::ops::RangeInclusive<N>) {
    together(ui, label, |ui| {
        let label = ui.label(label);
        ui.add(egui::DragValue::new(value).range(range).clamp_existing_to_range(false)).labelled_by(label.id);
    });
}

/// A drop-down with its label before it, read by that label, kept together.
fn pick(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, selected: impl Into<egui::WidgetText>, width: f32, contents: impl FnOnce(&mut Ui)) {
    together(ui, label, |ui| combo(ui, salt, label, selected, width, contents));
}

/// A text field with its label before it, read by that label, kept together.
fn entry(ui: &mut Ui, label: &str, words: &mut String, hint: &str, width: f32) -> egui::Response {
    let width = hinted(ui, hint, width);
    together(ui, label, |ui| field(ui, label, words, hint, width))
}

/// How wide a text field is drawn: `width`, or as wide as its hint when that's wider, so the hint is never cut short
/// (the editors' audit, 29 December 2026: "kick (empty: any vote)" showed as "kick (empty: …", the part that says what
/// an empty one means). A field's words sit inside egui's margin, its buttons' padding on each side.
fn hinted(ui: &Ui, hint: &str, width: f32) -> f32 {
    let words = egui::WidgetText::from(hint).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    width.max((words.size().x + 2.0 * ui.spacing().button_padding.x + 1.0).ceil())
}

/// A tick box, its words kept on one line with it (never wrapped at a row's end).
fn tick(ui: &mut Ui, value: &mut bool, words: &str) {
    together(ui, words, |ui| ui.checkbox(value, words));
}

/// A text field read as something else (a range, a time, a count's change, a list), its label before it. What's typed
/// is kept as typed ([`RuleDraft::typed`]); the value it reads as, once it's typed into and as long as it reads, for
/// the rule to take. While it doesn't read, its text is red, why is said on hover and under the read-back (the rule
/// can't be saved till then).
fn read_entry<T>(ui: &mut Ui, fx: &mut Fx<'_>, label: &str, hint: &str, width: f32, now: String, read: impl Fn(&str) -> Result<T, String>) -> Option<T> {
    let key = format!("{}/{label}", fx.path);
    let typed = fx.typed.contains_key(&key);
    let mut text = fx.typed.get(&key).cloned().unwrap_or(now);
    let wrong = if typed { read(&text).err() } else { None };
    let width = hinted(ui, hint, width);
    let changed = together(ui, label, |ui| {
        let shown = ui.label(label);
        let edit = egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(width).text_color_opt(wrong.as_ref().map(|_| red()));
        let response = ui.add(edit).labelled_by(shown.id);
        let response = match &wrong {
            Some(why) => response.on_hover_text(capital(why)),
            None => response,
        };
        response.changed()
    });
    if changed {
        fx.typed.insert(key.clone(), text.clone());
        // Its colour follows what's typed now
        ui.ctx().request_repaint();
    }
    if !fx.typed.contains_key(&key) {
        return None;
    }
    match read(&text) {
        Ok(value) => Some(value),
        Err(why) => {
            fx.unread.push(format!("{}: {why}", fx.named));
            None
        }
    }
}

/// Words or IDs listed with any of `between` between them, blanks left out.
fn listed(text: &str, between: &[char]) -> Vec<String> {
    text.split(between).map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect()
}

/// A range (`10-`, `-5`, `3-8`, `4`) as one field, read as the lines read it.
fn span_entry(ui: &mut Ui, fx: &mut Fx<'_>, label: &str, what: &str, span: &mut Span) {
    if let Some(read) = read_entry(ui, fx, label, "10-, -5, 3-8 or 4", 110.0, span.word(), |text| Span::parse(what, text)) {
        *span = read;
    }
}

/// A time (`10m`, `2h`) as one field, or none when it's left empty (`empty` says what none is).
fn time_entry(ui: &mut Ui, fx: &mut Fx<'_>, what: &str, empty: &str, seconds: &mut Option<u32>) {
    let hint = format!("10m (empty: {empty})");
    let now = seconds.map(seconds_word).unwrap_or_default();
    if let Some(read) = read_entry(ui, fx, "For", &hint, 180.0, now, |text| if text.trim().is_empty() { Ok(None) } else { seconds_of(what, text).map(Some) }) {
        *seconds = read;
    }
}

fn rank_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, rank: &mut Rank) {
    let shown = rank.said().to_owned();
    pick(ui, salt, label, shown, 150.0, |ui| {
        for r in RANKS {
            ui.selectable_value(rank, r, r.said());
        }
    });
}

fn place_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, place: &mut Place) {
    let said = |p: Place| match p {
        Place::Any => "any server",
        Place::Here => "this server",
        Place::Others => "the other servers",
    };
    pick(ui, salt, label, said(*place), 140.0, |ui| {
        for p in [Place::Any, Place::Here, Place::Others] {
            ui.selectable_value(place, p, said(p));
        }
    });
}

fn where_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, to: &mut Where, servers: &[(i64, String)]) {
    let names = Names { servers, channels: &[] };
    let shown = er::read::where_said(*to, &names);
    pick(ui, salt, "On", shown, 140.0, |ui| {
        ui.selectable_value(to, Where::Here, "this server");
        ui.selectable_value(to, Where::Every, "every server");
        ui.selectable_value(to, Where::Others, "the other servers");
        for (id, name) in servers {
            ui.selectable_value(to, Where::Server(*id), name.as_str());
        }
    });
}

fn server_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, server: &mut i64, servers: &[(i64, String)]) {
    let shown = servers.iter().find(|(id, _)| id == server).map_or_else(|| format!("server {server}"), |(_, n)| n.clone());
    pick(ui, salt, label, shown, 140.0, |ui| {
        for (id, name) in servers {
            ui.selectable_value(server, *id, name.as_str());
        }
    });
}

fn team_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, team: &mut String) {
    let shown = er::plan::titled(team);
    pick(ui, salt, label, shown, 100.0, |ui| {
        for t in er::TEAMS {
            ui.selectable_value(team, t.to_owned(), er::plan::titled(t));
        }
    });
}

/// Whom a mark is on: one of the trigger's (player, target, killer, victim), or a pair of them, the first who it's on
/// and the second whom it's about.
fn whom_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, whom: &mut Whom) {
    let mut every: Vec<Whom> = Someone::ALL.into_iter().map(Whom::one).collect();
    for on in Someone::ALL {
        every.extend(Someone::ALL.into_iter().filter(|about| *about != on).map(|about| Whom::pair(on, about)));
    }
    pick(ui, salt, "On", whom.said(), 260.0, |ui| {
        for w in every {
            ui.selectable_value(whom, w, w.said());
        }
    });
}

/// A counter as a block names it: its name, whose it is, and when it goes back to 0.
fn counter_fields(ui: &mut Ui, salt: &str, counter: &mut Counter) {
    entry(ui, "Counter", &mut counter.name, "kills_today", 140.0);
    let whose = |of: CounterOf| match of {
        CounterOf::Each(Someone::Player) => "the player's",
        CounterOf::Each(Someone::Target) => "the vote's target's",
        CounterOf::Each(Someone::Killer) => "the killer's",
        CounterOf::Each(Someone::Victim) => "the victim's",
        CounterOf::Server => "each server's",
        CounterOf::All => "one for all",
    };
    pick(ui, (salt, "counter whose"), "Whose", whose(counter.of), 150.0, |ui| {
        for of in Someone::ALL.into_iter().map(CounterOf::Each).chain([CounterOf::Server, CounterOf::All]) {
            ui.selectable_value(&mut counter.of, of, whose(of));
        }
    });
    let back = |reset: Reset| match reset {
        Reset::Never => "never",
        Reset::Daily => "each day",
        Reset::EachGame => "each game",
    };
    pick(ui, (salt, "counter reset"), "Back to 0", back(counter.reset), 100.0, |ui| {
        for reset in [Reset::Never, Reset::Daily, Reset::EachGame] {
            ui.selectable_value(&mut counter.reset, reset, back(reset));
        }
    });
}

/// The placeholders a message may name, said on a message box's hover.
fn placeholders() -> String {
    let each: Vec<String> = er::words::PLACEHOLDERS.iter().map(|p| format!("{{{p}}}")).collect();
    format!("Placeholders: {}, and {{count:<a counter's name>}} (which are filled depends on the trigger)", each.join(" "))
}

/// A message box, wide, with the placeholders it may use said on hover.
fn message(ui: &mut Ui, label: &str, words: &mut String) {
    entry(ui, label, words, "what it says ({player}, {server}, {players}…)", 420.0).on_hover_text(placeholders());
}

/// Several messages, one a line, in a box three lines tall.
fn messages(ui: &mut Ui, texts: &mut Vec<String>) {
    lines_box(ui, "Messages, one a line", texts);
}

/// Several lines of words (messages, a poll's answers), one a line, in a box three lines tall, read by `label`.
fn lines_box(ui: &mut Ui, label: &str, texts: &mut Vec<String>) {
    let mut joined = texts.join("\n");
    together(ui, label, |ui| {
        let label = ui.label(label);
        if ui.add(egui::TextEdit::multiline(&mut joined).desired_rows(3).desired_width(420.0)).labelled_by(label.id).on_hover_text(placeholders()).changed() {
            *texts = joined.split('\n').map(str::to_owned).collect();
        }
    });
}

/// WHEN's fields.
fn trigger_fields(ui: &mut Ui, fx: &mut Fx<'_>, when: &mut Trigger, medals: &mut String) {
    match when {
        Trigger::Medal { .. } => {
            entry(ui, "Medals", medals, "Double Kill, Killjoy (empty: any)", 300.0).on_hover_text(format!("The game's names: {}", er::medals().join(", ")));
        }
        Trigger::KillsReached { kills } => number(ui, "Kills", kills, 1..=500),
        Trigger::FrameRateUnder { fps } => number(ui, "Under (fps)", fps, 5..=59),
        Trigger::FrameRateBack { fps } => number(ui, "Back to (fps)", fps, 5..=60),
        Trigger::Vote { subject } => {
            let mut typed = subject.clone().unwrap_or_default();
            entry(ui, "Vote", &mut typed, "kick (empty: any vote)", 120.0);
            *subject = (!typed.trim().is_empty()).then_some(typed);
        }
        Trigger::Down { seconds } => number(ui, "Down for (s)", seconds, 15..=3600),
        Trigger::PlayersUpTo { players } | Trigger::PlayersUnder { players } => number(ui, "Players", players, 1..=128),
        Trigger::Every { minutes } => number(ui, "Minutes", minutes, 1..=10_080),
        Trigger::At { clock } => {
            entry(ui, "Times", clock, "minute hour day month weekday: 0 20 * * 5", 220.0);
        }
        Trigger::Chat { words, channel } => {
            if let Some(read) = read_entry(ui, fx, "Words", "gg, good game", 240.0, words.join(", "), |text| Ok(listed(text, &[',']))) {
                *words = read;
            }
            fn said(channel: Option<&str>) -> &'static str {
                match channel {
                    None => "any chat",
                    Some("global") => "global chat",
                    Some("team") => "team chat",
                    Some(_) => "a chat Huragok doesn't know",
                }
            }
            pick(ui, "chat channel", "In", said(channel.as_deref()), 110.0, |ui| {
                ui.selectable_value(channel, None, said(None));
                for c in er::CHANNELS {
                    ui.selectable_value(channel, Some(c.to_owned()), said(Some(c)));
                }
            });
        }
        Trigger::BackAfter { days } => number(ui, "Away for at least (days)", days, 1..=3650),
        Trigger::OnFor { minutes } => number(ui, "On for (min)", minutes, 1..=1440),
        Trigger::RankGiven { rank } => {
            let shown = rank.map_or("any rank", Rank::said);
            pick(ui, "rank given", "Rank", shown, 150.0, |ui| {
                ui.selectable_value(rank, None, "any rank");
                for r in RANKS {
                    ui.selectable_value(rank, Some(r), r.said());
                }
            });
        }
        Trigger::Counter { counter, value } => {
            counter_fields(ui, "when", counter);
            number(ui, "Reaches", value, -1_000_000_000..=1_000_000_000);
        }
        Trigger::VoteEnded { state, subject } => {
            let said = |s: Option<VoteEnd>| s.map_or("any way", |s| s.word());
            pick(ui, "vote ended", "Ended", said(*state), 110.0, |ui| {
                ui.selectable_value(state, None, said(None));
                for s in VoteEnd::ALL {
                    ui.selectable_value(state, Some(s), said(Some(s)));
                }
            });
            optional_entry(ui, "Vote", subject, "kick (empty: any vote)", 120.0);
        }
        Trigger::TeamScore { score } => number(ui, "Score", score, 1..=100_000),
        Trigger::PollAnswered { answer } => optional_entry(ui, "Won by", answer, "Slayer (empty: any outcome)", 200.0),
        Trigger::VoteGate { subject } => optional_entry(ui, "Vote", subject, "kick (empty: any vote)", 120.0),
        Trigger::BotJoin { name } | Trigger::BotLeave { name } => optional_entry(ui, "Bot", name, "DJ1 (empty: any bot)", 160.0),
        Trigger::PanelPress { panel, button } => {
            optional_entry(ui, "Panel", panel, "news (empty: any panel)", 160.0);
            optional_entry(ui, "Button", button, "Yes (empty: any button)", 160.0);
        }
        Trigger::FirstKill
        | Trigger::Betrayal
        | Trigger::Join
        | Trigger::Leave
        | Trigger::GameStart
        | Trigger::GameEnd
        | Trigger::Ballot
        | Trigger::Back
        | Trigger::Full
        | Trigger::Empty
        | Trigger::FirstJoin
        | Trigger::NewName
        | Trigger::Death
        | Trigger::Suicide
        | Trigger::TeamChanged
        | Trigger::RankTaken
        | Trigger::Linked
        | Trigger::Cheat
        | Trigger::ServerStarted
        | Trigger::ServerRestarted
        | Trigger::UpdateWaiting
        | Trigger::Refused => {}
    }
}

/// One condition's fields (a `not`'s and an `any_of`'s are their conditions, each a block of its own).
fn condition_fields(ui: &mut Ui, fx: &mut Fx<'_>, condition: &mut Condition) {
    let salt = fx.path.clone();
    let servers = fx.servers;
    match condition {
        Condition::Players { server, at_least, at_most } => {
            number(ui, "At least", at_least, 0..=128);
            number(ui, "At most", at_most, 0..=128);
            let mut picked = server.unwrap_or(0);
            let shown = if picked == 0 { "this server".to_owned() } else { servers.iter().find(|(id, _)| *id == picked).map_or_else(|| format!("server {picked}"), |(_, n)| n.clone()) };
            pick(ui, (&salt, "players on"), "On", shown, 130.0, |ui| {
                ui.selectable_value(&mut picked, 0, "this server");
                for (id, name) in servers {
                    ui.selectable_value(&mut picked, *id, name.as_str());
                }
            });
            *server = (picked != 0).then_some(picked);
        }
        Condition::StaffOn { rank, place, on } => {
            let shown = if *on { "someone" } else { "nobody" };
            pick(ui, (&salt, "staff on"), "Is", shown, 100.0, |ui| {
                ui.selectable_value(on, true, "someone");
                ui.selectable_value(on, false, "nobody");
            });
            rank_combo(ui, (&salt, "staff rank"), "of rank", rank);
            place_combo(ui, (&salt, "staff place"), "or above, on", place);
        }
        Condition::PlayerRank { rank, or_above } | Condition::TargetRank { rank, or_above } => {
            rank_combo(ui, (&salt, "rank"), "Rank", rank);
            ui.checkbox(or_above, "or above");
        }
        Condition::Kd { kd, kills } => {
            together(ui, "Kills for each death", |ui| {
                let label = ui.label("Kills for each death");
                ui.add(egui::DragValue::new(kd).range(0.0..=100.0).speed(0.1).max_decimals(2)).labelled_by(label.id);
            });
            number(ui, "With at least (kills)", kills, 0..=500);
        }
        Condition::Day { days } => {
            for day in [Day::Monday, Day::Tuesday, Day::Wednesday, Day::Thursday, Day::Friday, Day::Saturday, Day::Sunday] {
                let mut on = days.contains(&day);
                let word = format!("{day:?}");
                if ui.checkbox(&mut on, &word[..3]).changed() {
                    if on {
                        days.push(day);
                        days.sort();
                    } else {
                        days.retain(|d| *d != day);
                    }
                }
            }
        }
        Condition::Time { from, to } => {
            entry(ui, "From", from, "18:00", 60.0);
            entry(ui, "To", to, "23:59", 60.0);
        }
        Condition::FrameRateUnder { fps } => number(ui, "Under (fps)", fps, 5..=60),
        Condition::Map { words } | Condition::Mode { words } => {
            entry(ui, "Words", words, "guardian", 160.0);
        }
        Condition::ServerIs { server, state } => {
            server_combo(ui, (&salt, "server is"), "Server", server, servers);
            let said = |s: ServerState| match s {
                ServerState::Up => "up",
                ServerState::Down => "down",
                ServerState::Full => "full",
                ServerState::Empty => "empty",
            };
            pick(ui, (&salt, "server state"), "is", said(*state), 80.0, |ui| {
                for s in [ServerState::Up, ServerState::Down, ServerState::Full, ServerState::Empty] {
                    ui.selectable_value(state, s, said(s));
                }
            });
        }
        Condition::TeamsUneven { gap } => {
            number(ui, "Biggest team ahead of the smallest by at least (players)", gap, er::GAP_LEAST..=er::GAP_MOST);
        }
        Condition::Not { condition } => not_fields(ui, fx, condition),
        Condition::AnyOf { conditions } => any_of_fields(ui, fx, conditions),
        Condition::NameIs { name } => {
            entry(ui, "Name", name, "John Halo (*halo*: a * matches anything)", 260.0);
        }
        Condition::NameHas { words } => {
            entry(ui, "Words", words, "halo", 200.0);
        }
        Condition::PlayerId { ids } => {
            if let Some(read) = read_entry(ui, fx, "IDs", "64 hex characters each, commas between", 420.0, ids.join(", "), |text| Ok(listed(text, &[',', ' ', ';']))) {
                *ids = read;
            }
        }
        Condition::Marked { mark, whom, here } => {
            entry(ui, "Mark", mark, "regulars", 140.0);
            whom_combo(ui, (&salt, "marked whom"), whom);
            tick(ui, here, "only one made on this server");
        }
        Condition::FirstTime | Condition::Linked | Condition::Alive | Condition::Muted => {}
        Condition::Visits { span } => span_entry(ui, fx, "Visits", "visits", span),
        Condition::KnownFor { days } => number(ui, "First seen at least (days ago)", days, 0..=3650),
        Condition::Team { team } => team_combo(ui, (&salt, "team"), "Team", team),
        Condition::Kills { span } => span_entry(ui, fx, "Kills", "kills", span),
        Condition::Deaths { span } => span_entry(ui, fx, "Deaths", "deaths", span),
        Condition::Betrayals { span } => span_entry(ui, fx, "Betrayals", "betrayals", span),
        Condition::Suicides { span } => span_entry(ui, fx, "Suicides", "suicides", span),
        Condition::Strikes { span } => span_entry(ui, fx, "Strikes", "strikes", span),
        Condition::Counter { counter, span } => {
            counter_fields(ui, &salt, counter);
            span_entry(ui, fx, "In range", "a counter's range", span);
        }
        Condition::Chance { percent } => number(ui, "Chance (%)", percent, 1..=99),
        Condition::Date { from, to } => {
            entry(ui, "From (MM-DD)", from, "12-24", 60.0);
            entry(ui, "To (MM-DD)", to, "12-26", 60.0);
        }
        Condition::Phase { phase } => {
            let said = |p: &str| p.replace('_', " ");
            pick(ui, (&salt, "phase"), "Phase", said(phase), 110.0, |ui| {
                for p in er::PHASES {
                    ui.selectable_value(phase, p.to_owned(), said(p));
                }
            });
        }
        Condition::TeamSize { team, span } => {
            team_combo(ui, (&salt, "team size"), "Team", team);
            span_entry(ui, fx, "Players", "a team's size", span);
        }
        Condition::Tag { tag } => {
            entry(ui, "Tag", tag, "ABC", 60.0);
        }
        Condition::Device { devices } => {
            let hint = "fingerprints, commas between (none: the server has none)";
            if let Some(read) = read_entry(ui, fx, "Devices", hint, 320.0, devices.join(", "), |text| Ok(listed(text, &[',']))) {
                *devices = read;
            }
        }
        Condition::Score { team, span } => {
            team_combo(ui, (&salt, "score team"), "Team", team);
            span_entry(ui, fx, "Score", "a team's score", span);
        }
        Condition::ScoreGap { span } => span_entry(ui, fx, "Ahead by", "a lead", span),
        Condition::NextIs { words } => {
            entry(ui, "Words", words, "guardian", 160.0);
        }
    }
}

/// The column of a block's kind drop-down within a `not` or an `any_of` `depth` deep (1: in a condition of the rule's).
fn nested_column(depth: usize) -> usize {
    (Column::Nested as usize + depth.saturating_sub(1)).min(COLUMNS - 1)
}

/// A `not`'s condition: a line of its own ("not", its kind: any but `not` and `any_of`), its fields under it.
fn not_fields(ui: &mut Ui, fx: &mut Fx<'_>, inner: &mut Condition) {
    let mut picked = inner.kind().to_owned();
    let column = nested_column(fx.depth + 1);
    let salt = format!("{} not kind", fx.path);
    head(ui, fx.lined(), column, "not", salt, &CONDITIONS, |kind| !matches!(kind, "not" | "any_of"), &mut picked, |_| {});
    if picked != inner.kind() {
        *inner = condition_of(&picked, fx.first_server);
        let gone = format!("{}n", fx.path);
        fx.typed.retain(|key, _| !key.starts_with(&gone));
    }
    let (kind, wrap) = (inner.kind(), !nests(inner));
    let mut own = fx.within("n", "not");
    fields(ui, (own.path.clone(), kind), wrap, |ui| condition_fields(ui, &mut own, inner));
}

/// An `any_of`'s alternatives: each a line "or 1", "or 2"… with its kind (any but `any_of`) and Remove, its fields under
/// it; then Add an alternative. Two at least, [`er::ANY_OF_MOST`] at most.
fn any_of_fields(ui: &mut Ui, fx: &mut Fx<'_>, conditions: &mut Vec<Condition>) {
    let list = format!("{}o", fx.path);
    let column = nested_column(fx.depth + 1);
    let count = conditions.len();
    let mut gone = None;
    for (k, alternative) in conditions.iter_mut().enumerate() {
        let number = format!("or {}", k + 1);
        let mut picked = alternative.kind().to_owned();
        head(ui, fx.lined(), column, &number, (list.as_str(), k), &CONDITIONS, |kind| kind != "any_of", &mut picked, |ui| {
            if ui.add_enabled(count > 2, egui::Button::new("Remove").small()).on_hover_text("this alternative (an any_of holds two at least)").clicked() {
                gone = Some(k);
            }
        });
        if picked != alternative.kind() {
            *alternative = condition_of(&picked, fx.first_server);
            rekey(fx.typed, &list, |at| (at != k).then_some(at));
        }
        let (kind, wrap) = (alternative.kind(), !nests(alternative));
        let mut own = fx.within(&format!("o{k}"), &number);
        fields(ui, (own.path.clone(), kind), wrap, |ui| condition_fields(ui, &mut own, alternative));
    }
    if let Some(k) = gone {
        conditions.remove(k);
        rekey(fx.typed, &list, closed_up(k));
    }
    if ui.add_enabled(conditions.len() < er::ANY_OF_MOST, egui::Button::new("Add an alternative")).on_hover_text(format!("{} at most", er::ANY_OF_MOST)).clicked() {
        conditions.push(condition_of("players", fx.first_server));
    }
}

/// One step's fields.
fn step_fields(ui: &mut Ui, fx: &mut Fx<'_>, step: &mut Step) {
    let salt = fx.path.clone();
    let (servers, channels) = (fx.servers, fx.channels);
    match step {
        Step::Say { to, text, color } => {
            where_combo(ui, (&salt, "say where"), to, servers);
            let now = color.clone().unwrap_or_default();
            if let Some(read) = read_entry(ui, fx, "Colour", "#33aaff (empty: the server's)", 170.0, now, |t| if t.trim().is_empty() { Ok(None) } else { play::colour(t).map(Some) }) {
                *color = read;
            }
            message(ui, "Message", text);
        }
        Step::SayInTurn { to, texts } | Step::SayRandom { to, texts } => {
            where_combo(ui, (&salt, "turn where"), to, servers);
            messages(ui, texts);
        }
        Step::TellPlayer { text } => message(ui, "Message", text),
        Step::TellStaff { rank, place, text } => {
            rank_combo(ui, (&salt, "tell rank"), "Each", rank);
            place_combo(ui, (&salt, "tell place"), "or above, on", place);
            message(ui, "Message", text);
        }
        Step::Post { channel, text } => {
            if channels.is_empty() {
                ui.label(RichText::new("The bot can't list a channel it can post in: switch it on, and let it come online.").color(red()));
            } else {
                let shown = channels.iter().find(|(id, _)| id == channel).map_or_else(|| if channel.is_empty() { "pick one".to_owned() } else { format!("{channel} (the bot can't post there)") }, |(_, n)| format!("#{n}"));
                pick(ui, (&salt, "post channel"), "In", shown, 170.0, |ui| {
                    for (id, name) in channels {
                        ui.selectable_value(channel, id.clone(), format!("#{name}"));
                    }
                });
            }
            message(ui, "Message", text);
        }
        Step::Wait { seconds } => number(ui, "Seconds", seconds, 1..=300),
        Step::MovePlayer { team } => team_combo(ui, (&salt, "team"), "To", team),
        Step::Kick { reason } => message(ui, "Reason", reason),
        Step::KickFor { seconds, reason } => {
            if let Some(read) = read_entry(ui, fx, "For", "10m, 2h or 1d", 90.0, seconds_word(*seconds), |text| seconds_of("a kick's time", text)) {
                *seconds = read;
            }
            message(ui, "Reason", reason);
        }
        Step::Mute { silence, seconds, reason } => {
            pick(ui, (&salt, "silence"), "Silence", silence.said(), 190.0, |ui| {
                for s in [Silence::Voice, Silence::Text, Silence::All] {
                    ui.selectable_value(silence, s, s.said());
                }
            });
            time_entry(ui, fx, "a mute's time", "as long as the server keeps it", seconds);
            message(ui, "Reason", reason);
        }
        Step::Note { text } => message(ui, "Note", text),
        Step::Voice { voice, on, minutes } => {
            pick(ui, (&salt, "voice"), "Voice", voice.said(), 170.0, |ui| {
                for v in Voice::EVERY {
                    ui.selectable_value(voice, v, v.said());
                }
            });
            pick(ui, (&salt, "voice on"), "Turn it", if *on { "on" } else { "off" }, 60.0, |ui| {
                ui.selectable_value(on, true, "on");
                ui.selectable_value(on, false, "off");
            });
            let mut back = minutes.unwrap_or(0);
            number(ui, "Back after (min, 0: it stays)", &mut back, 0..=10_080);
            *minutes = (back > 0).then_some(back);
        }
        Step::Count { counter, change } => {
            counter_fields(ui, &salt, counter);
            if let Some(read) = read_entry(ui, fx, "Change", "+1, -1 or = 0", 80.0, change.word(), Change::parse) {
                *change = read;
            }
        }
        Step::Mark { mark, whom, seconds, here } => {
            entry(ui, "Mark", mark, "kick_voted", 140.0);
            whom_combo(ui, (&salt, "mark whom"), whom);
            time_entry(ui, fx, "a mark's time", "for good", seconds);
            tick(ui, here, "on this server only");
        }
        Step::Unmark { mark, whom, here } => {
            entry(ui, "Mark", mark, "kick_voted", 140.0);
            whom_combo(ui, (&salt, "unmark whom"), whom);
            tick(ui, here, "the one made on this server only");
        }
        Step::Poll { seconds, question, answers } => {
            number(ui, "Open for (s)", seconds, play::POLL_SECONDS.0..=play::POLL_SECONDS.1);
            message(ui, "Question", question);
            lines_box(ui, "Answers, one a line (2-6, no |)", answers);
        }
        Step::Dm { text } => message(ui, "Message", text),
        Step::DenyVote { reason } => message(ui, "Reason", reason),
        Step::StartVote { vote } => {
            pick(ui, (&salt, "start vote"), "Vote", play::vote_said(vote), 300.0, |ui| {
                for v in play::START_VOTES {
                    ui.selectable_value(vote, v.to_owned(), play::vote_said(v));
                }
            });
        }
        Step::NextMap { game } => {
            let mut clear = game.is_none();
            pick(ui, (&salt, "next map"), "Do", if clear { "take the next game off the queue" } else { "set the next game" }, 240.0, |ui| {
                ui.selectable_value(&mut clear, false, "set the next game");
                ui.selectable_value(&mut clear, true, "take the next game off the queue");
            });
            if clear {
                *game = None;
            } else {
                let next = game.get_or_insert_with(guardian_slayer);
                game_fields(ui, next, "empty: the mode played now");
            }
        }
        Step::QueueAdd { game } => game_fields(ui, game, "empty: the mode played now"),
        Step::Load { game } => game_fields(ui, game, "Slayer"),
        Step::Forge { switch, value } => {
            let before = switch.clone();
            pick(ui, (&salt, "forge switch"), "Switch", switch.clone(), 120.0, |ui| {
                for s in play::FORGE_SWITCHES {
                    ui.selectable_value(switch, s.to_owned(), s);
                }
            });
            if *switch != before {
                *value = match switch.as_str() {
                    "gravity" => "50",
                    "sky" | "atmosphere" => "off",
                    _ => "on",
                }
                .to_owned();
            }
            let hint = match switch.as_str() {
                "gravity" => "a percentage (10-500) or off",
                "sky" => "a sky's name, or off",
                "atmosphere" => "fog=off, or off",
                _ => "on or off",
            };
            let which = switch.clone();
            if let Some(read) = read_entry(ui, fx, "Value", hint, 160.0, value.clone(), |text| play::forge_value(&which, text)) {
                *value = read;
            }
        }
        Step::ServerName { text } => message(ui, "Name", text),
        Step::MaxPing { ms } => {
            let mut limit = ms.unwrap_or(0);
            number(ui, "Limit (ms, 0: none)", &mut limit, 0..=play::PING.1);
            *ms = (limit > 0).then_some(limit);
        }
        Step::TeamCount { teams } => number(ui, "Teams", teams, play::TEAM_COUNT.0..=play::TEAM_COUNT.1),
        Step::Joins { open } => {
            pick(ui, (&salt, "joins"), "Joins", if *open { "open" } else { "closed" }, 90.0, |ui| {
                ui.selectable_value(open, true, "open");
                ui.selectable_value(open, false, "closed");
            });
        }
        Step::Weight { of, name, mode, weight } => {
            let said = |o: &str| match o {
                "gametype" => "a game type",
                "game" => "a map in a mode",
                _ => "a map",
            };
            pick(ui, (&salt, "weight of"), "Of", said(of), 140.0, |ui| {
                for o in play::WEIGHT_OF {
                    ui.selectable_value(of, o.to_owned(), said(o));
                }
            });
            entry(ui, if of == "gametype" { "Game type" } else { "Map" }, name, if of == "gametype" { "Slayer" } else { "Guardian" }, 160.0);
            if of == "game" {
                let mut typed = mode.clone().unwrap_or_default();
                entry(ui, "Mode", &mut typed, "Slayer", 160.0);
                *mode = Some(typed);
            } else {
                *mode = None;
            }
            let shown = weight.map_or_else(|| "the file's (reset)".to_owned(), |w| w.to_string());
            pick(ui, (&salt, "weight"), "Weight", shown, 130.0, |ui| {
                ui.selectable_value(weight, None, "the file's (reset)");
                for w in 0..=play::WEIGHT_MOST {
                    ui.selectable_value(weight, Some(w), w.to_string());
                }
            });
        }
        Step::SaveForge { name } => optional_entry(ui, "Name", name, "Night build (empty: the date and time)", 220.0),
        Step::Panel { id, title, lines, buttons, progress, slot, color, timeout } => {
            entry(ui, "Panel", id, "news", 120.0);
            message(ui, "Title", title);
            panel_fields(ui, fx, (lines, buttons, progress, slot, color, timeout), "the server's own");
        }
        Step::PanelUpdate { id, lines, buttons, progress, slot, color, timeout } => {
            entry(ui, "Panel", id, "news", 120.0);
            panel_fields(ui, fx, (lines, buttons, progress, slot, color, timeout), "as it is");
        }
        Step::PanelHide { id } => {
            entry(ui, "Panel", id, "news", 120.0);
        }
        Step::Shuffle
        | Step::CancelVote
        | Step::Balance
        | Step::AllowVote
        | Step::PassVote
        | Step::QueueClear
        | Step::Next
        | Step::Replay
        | Step::EndRound
        | Step::EndGame
        | Step::SaveState
        | Step::RestartWhenEmpty
        | Step::RestartAfterGame => {}
    }
}

/// A panel's parts, as the window edits them (a `panel`'s and a `panel_update`'s).
type PanelParts<'a> = (&'a mut Vec<String>, &'a mut Vec<String>, &'a mut Option<String>, &'a mut Option<String>, &'a mut Option<String>, &'a mut Option<u32>);

/// A panel's parts: its lines and its buttons (labels only: never a command), its progress, where it shows, its colour
/// and how long. `empty` says what a part left empty is (the server's own, for a new panel; as it is, for a change).
fn panel_fields(ui: &mut Ui, fx: &mut Fx<'_>, (lines, buttons, progress, slot, color, timeout): PanelParts<'_>, empty: &str) {
    lines_box(ui, "Lines, one a line (up to 4)", lines);
    lines_box(ui, "Buttons, one a line (up to 6, labels only)", buttons);
    let hint = format!("0-100, {{count:votes}} or off (empty: {})", if empty == "as it is" { "as it is" } else { "none" });
    if let Some(read) = read_entry(ui, fx, "Progress", &hint, 200.0, progress.clone().unwrap_or_default(), |t| if t.trim().is_empty() { Ok(None) } else { play::panel_progress(t).map(Some) }) {
        *progress = read;
    }
    let said = |s: Option<&str>| s.map_or_else(|| empty.to_owned(), |s| format!("the {s}"));
    pick(ui, (fx.path.as_str(), "panel slot"), "Shows at", said(slot.as_deref()), 140.0, |ui| {
        ui.selectable_value(slot, None, said(None));
        for s in play::PANEL_SLOTS {
            ui.selectable_value(slot, Some(s.to_owned()), said(Some(s)));
        }
    });
    let hint = format!("#33aaff or off (empty: {empty})");
    if let Some(read) = read_entry(ui, fx, "Colour", &hint, 180.0, color.clone().unwrap_or_default(), |t| if t.trim().is_empty() { Ok(None) } else { play::panel_colour(t).map(Some) }) {
        *color = read;
    }
    let hint = format!("30s, 5m or stays (empty: {empty})");
    let now = match *timeout {
        Some(0) => "stays".to_owned(),
        Some(s) => seconds_word(s),
        None => String::new(),
    };
    let read = |t: &str| match t.trim().to_lowercase().as_str() {
        "" => Ok(None),
        "stays" | "0" => Ok(Some(0)),
        t => seconds_of("how long a panel shows", t).map(Some),
    };
    if let Some(read) = read_entry(ui, fx, "Shows for", &hint, 200.0, now, read) {
        *timeout = read;
    }
}

/// The draft as it would be saved: a medal trigger's medals read from what's typed, blank messages left out, and off
/// while it's a new rule that starts off ([`starts_off_why`]).
fn as_saved(draft: &RuleDraft) -> EventRule {
    let mut rule = draft.rule.clone();
    if starts_off_why(&rule).is_some() {
        rule.on = false;
    }
    if let Trigger::Medal { medals } = &mut rule.when {
        *medals = draft.medals.split(',').map(str::trim).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("any")).map(str::to_owned).collect();
    }
    for step in rule.then.iter_mut().chain(rule.otherwise.iter_mut()) {
        if let Step::SayInTurn { texts, .. } | Step::SayRandom { texts, .. } | Step::Poll { answers: texts, .. } = step {
            texts.retain(|t| !t.trim().is_empty());
        }
        if let Step::Panel { lines, buttons, .. } | Step::PanelUpdate { lines, buttons, .. } = step {
            lines.retain(|t| !t.trim().is_empty());
            buttons.retain(|t| !t.trim().is_empty());
        }
    }
    rule
}

fn draft_of(rule: EventRule) -> RuleDraft {
    let medals = if let Trigger::Medal { medals } = &rule.when { medals.join(", ") } else { String::new() };
    RuleDraft { rule, medals, typed: BTreeMap::new() }
}

/// Why a new rule like this starts off, in words, or none (one that reads uneven teams, kicks or mutes, or has a tier C
/// step: safety 3).
fn starts_off_why(rule: &EventRule) -> Option<String> {
    if rule.id != 0 || !rule.starts_off() {
        return None;
    }
    let steps = || rule.then.iter().chain(&rule.otherwise);
    let kicks = steps().any(|s| matches!(s, Step::Kick { .. } | Step::KickFor { .. }));
    let mutes = steps().any(|s| matches!(s, Step::Mute { .. }));
    let mut each: Vec<&str> = match (kicks, mutes) {
        (true, true) => vec!["kicks and mutes players"],
        (true, false) => vec!["kicks players"],
        (false, true) => vec!["mutes players"],
        (false, false) => Vec::new(),
    };
    if steps().any(Step::tier_c) {
        each.push("changes what plays, a live setting or a vote, or restarts the server");
    }
    let joined = each.join(" and ");
    let acts = (!each.is_empty()).then_some(joined.as_str());
    Some(match (rule.reads_teams(), acts) {
        (true, None) => "A rule that reads uneven teams starts off: check its gap, keep it, then turn it on in the list.".to_owned(),
        (false, Some(acts)) => format!("A rule that {acts} starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list."),
        (true, Some(acts)) => format!("A rule that reads uneven teams and {acts} starts off: check its gap, keep it, try it on a server, then turn it on in the list."),
        (false, None) => "This rule starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list.".to_owned(),
    })
}

/// How wide a block's kind drop-down is drawn (wider when a kind's words need it).
const KIND_WIDTH: f32 = 230.0;

/// The columns of kind drop-downs: each block's number is followed by its drop-down at the same place as every other
/// block's of its column (the widest number's). Blocks within a `not` or an `any_of` have a column for each depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    Condition,
    Step,
    Otherwise,
    /// 1 deep; [`nested_column`] gives the deeper ones.
    Nested,
}

/// The columns kept: the three lists, then a block within others up to 3 deep (`not any_of`, its `or not`).
const COLUMNS: usize = 6;

/// Where the blocks' kind drop-downs and buttons go, from the window's left, as last frame drew them (see [`head`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lined {
    /// Past the widest number of each column ("Condition 8", "Step 8", "Otherwise 8", "not" or "or 2"), with its gap:
    /// where their kinds' drop-downs start.
    number: [f32; COLUMNS],
    /// Past the widest number and drop-down of any block, at any depth, with its gap: where the buttons start.
    buttons: f32,
}

impl Lined {
    fn differs(self, other: Self) -> bool {
        let apart = |a: f32, b: f32| (a - b).abs() > 0.5;
        self.number.iter().zip(other.number).any(|(a, b)| apart(*a, b)) || apart(self.buttons, other.buttons)
    }
}

/// A block's first line: its number, its kind's drop-down (read by the number, offering the kinds of `table` that
/// `offer` lets through), and its buttons. The drop-down starts at the same place in every block of its column, and the
/// buttons in every block: past the widest as `was` has them (last frame's), this frame's measured into `now`.
#[allow(clippy::too_many_arguments)] // a block's first line: where it lines up, what it's called, what it offers, its buttons
fn head(
    ui: &mut Ui,
    (was, now): (Lined, &mut Lined),
    column: usize,
    number: &str,
    salt: impl Hash + std::fmt::Debug,
    table: &[(&'static str, &'static str)],
    offer: impl Fn(&str) -> bool,
    picked: &mut String,
    buttons: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        let label = ui.label(number);
        let reached = ui.cursor().left();
        now.number[column] = now.number[column].max(reached);
        ui.add_space((was.number[column] - reached).max(0.0));
        let shown = label_of(table, picked);
        egui::ComboBox::from_id_salt(salt)
            .width(KIND_WIDTH)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (kind, said) in table.iter().filter(|(kind, _)| offer(kind)) {
                    ui.selectable_value(picked, (*kind).to_owned(), *said);
                }
            })
            .response
            .labelled_by(label.id);
        let reached = ui.cursor().left();
        now.buttons = now.buttons.max(reached);
        ui.add_space((was.buttons - reached).max(0.0));
        buttons(ui);
    });
}

/// A block's fields, indented under its first line, marked on the left as egui marks what's indented: one wrapping row,
/// each label kept with its field by the field helpers, or (`wrap` false: a `not`'s or an `any_of`'s blocks) lines of
/// their own. A kind without fields takes no room at all (an indent would leave half an empty line and a stub of its
/// mark).
fn fields<R>(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, wrap: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let indent = ui.spacing().indent;
    let mut room = ui.available_rect_before_wrap();
    room.min.x += indent;
    // As tall as what's put in it, from nothing
    room.max.y = room.min.y;
    let layout = if wrap { Layout::left_to_right(Align::Center).with_main_wrap(true) } else { Layout::top_down(Align::Min) };
    let shown = ui.scope_builder(egui::UiBuilder::new().id_salt(salt).max_rect(room).layout(layout), add);
    let drawn = shown.response.rect;
    if drawn.height() > 2.0 && ui.visuals().indent_has_left_vline {
        let x = room.left() - 0.5 * indent;
        ui.painter().line_segment([egui::pos2(x, room.top()), egui::pos2(x, drawn.bottom() - 2.0)], ui.visuals().widgets.noninteractive.bg_stroke);
    }
    shown.inner
}

/// THEN's steps, or OTHERWISE's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Steps {
    Then,
    Otherwise,
}

/// A list of steps: each its number, kind and buttons (Up, Down, Remove), its fields under it.
fn step_list(ui: &mut Ui, fx: &mut Fx<'_>, which: Steps, steps: &mut Vec<Step>, first_channel: &str) {
    let (list, number, column, named, salt) = match which {
        Steps::Then => ("then", "Step", Column::Step, "THEN, step", "then"),
        Steps::Otherwise => ("else", "Otherwise", Column::Otherwise, "OTHERWISE, step", "else"),
    };
    let (mut gone, mut swap) = (None, None);
    let count = steps.len();
    for (at, step) in steps.iter_mut().enumerate() {
        let mut picked = step.kind().to_owned();
        head(ui, fx.lined(), column as usize, &format!("{number} {}", at + 1), (salt, "kind", at), &STEPS, |_| true, &mut picked, |ui| {
            if ui.add_enabled(at > 0, egui::Button::new("Up").small()).on_hover_text("this step one place earlier").clicked() {
                swap = Some((at - 1, at));
            }
            if ui.add_enabled(at + 1 < count, egui::Button::new("Down").small()).on_hover_text("this step one place later").clicked() {
                swap = Some((at, at + 1));
            }
            if ui.small_button("Remove").on_hover_text("this step").clicked() {
                gone = Some(at);
            }
        });
        if picked != step.kind() {
            *step = step_of(&picked, first_channel);
            rekey(fx.typed, list, |i| (i != at).then_some(i));
        }
        let kind = step.kind();
        let mut own = fx.within(&format!("{list}{at}"), &format!("{named} {}", at + 1));
        fields(ui, (salt, "fields", at, kind), true, |ui| step_fields(ui, &mut own, step));
    }
    if let Some((a, b)) = swap {
        steps.swap(a, b);
        rekey(fx.typed, list, |i| Some(if i == a { b } else if i == b { a } else { i }));
    }
    if let Some(at) = gone {
        steps.remove(at);
        rekey(fx.typed, list, closed_up(at));
    }
}

/// The form, open: WHEN, ONLY IF, THEN, OTHERWISE, where it runs and its limits, read back as it's written, checked
/// before it's sent.
fn form(gui: &mut Gui, ui: &mut Ui, view: &RulesView) {
    let Some(mut draft) = gui.rules.draft.clone() else { return };
    let servers = view.server_names();
    let channels = view.channels.clone();
    let first_server = servers.first().map_or(0, |(id, _)| *id);
    let first_channel = channels.first().map(|(id, _)| id.clone()).unwrap_or_default();
    let title = if draft.rule.id == 0 { "A new event rule".to_owned() } else { format!("Editing “{}”", draft.rule.name) };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(title).strong());
        // Decided 4 December 2026 for uneven teams, 26 December for kicks and mutes (safety 3): such a new rule never
        // acts by itself; it's turned on once kept and tried
        let starts_off = starts_off_why(&draft.rule);
        ui.horizontal(|ui| {
            field(ui, "Rule name", &mut draft.rule.name, "Welcome", 300.0);
            if starts_off.is_some() {
                // Shown off and saved off ([`as_saved`]); the box keeps what the host had it at, for when what makes
                // it start off is gone (the editors' audit, 29 December 2026: it was left off)
                ui.add_enabled(false, egui::Checkbox::new(&mut false, "On: it fires"));
            } else {
                ui.checkbox(&mut draft.rule.on, "On: it fires");
            }
        });
        if let Some(why) = starts_off {
            // Its own line, wrapping: beside the name it ran past a narrow window's edge
            ui.label(RichText::new(why).small().color(look::DIM));
        }
        ui.horizontal_wrapped(|ui| {
            let mut every = draft.rule.servers == er::Scope::Every;
            if ui.checkbox(&mut every, "On every server").changed() {
                draft.rule.servers = if every { er::Scope::Every } else { er::Scope::Some(servers.iter().map(|(id, _)| *id).collect()) };
            }
            if let er::Scope::Some(list) = &mut draft.rule.servers {
                for (id, name) in &servers {
                    let mut on = list.contains(id);
                    if ui.checkbox(&mut on, name.as_str()).changed() {
                        if on { list.push(*id) } else { list.retain(|s| s != id) }
                    }
                }
            }
        });
        ui.separator();
        // WHEN: its drop-down on one line, its fields under it
        let kind = draft.rule.when.kind();
        let mut picked = kind.to_owned();
        ui.horizontal(|ui| {
            ui.label(RichText::new("WHEN").strong());
            combo(ui, "when kind", "Trigger", label_of(&TRIGGERS, kind), 260.0, |ui| {
                for (k, label) in TRIGGERS {
                    ui.selectable_value(&mut picked, k.to_owned(), label);
                }
            });
        });
        if picked != kind {
            draft.rule.when = trigger_of(&picked);
            (draft.rule.cooldown, draft.rule.per_hour) = draft.rule.when.default_limits();
            draft.medals.clear();
            draft.typed.retain(|key, _| !key.starts_with("when"));
        }
        // Each condition and step: its number, kind and buttons, lined up in every block, then its fields under it
        let lined = ui.scope_id().with("event rule blocks lined");
        let was: Lined = ui.data(|d| d.get_temp(lined)).unwrap_or_default();
        let mut now = Lined::default();
        let mut unread: Vec<String> = Vec::new();
        {
            let RuleDraft { rule, medals, typed } = &mut draft;
            let mut fx = Fx {
                servers: &servers,
                channels: &channels,
                first_server,
                typed,
                unread: &mut unread,
                was,
                now: &mut now,
                path: String::new(),
                named: String::new(),
                depth: 0,
            };
            let when_kind = rule.when.kind();
            let mut own = fx.within("when", "WHEN");
            fields(ui, ("when fields", when_kind), true, |ui| trigger_fields(ui, &mut own, &mut rule.when, medals));
            ui.label(RichText::new("ONLY IF (all of them)").strong());
            let mut gone = None;
            for (at, condition) in rule.only_if.iter_mut().enumerate() {
                let mut picked = condition.kind().to_owned();
                head(ui, fx.lined(), Column::Condition as usize, &format!("Condition {}", at + 1), ("if kind", at), &CONDITIONS, |_| true, &mut picked, |ui| {
                    if ui.small_button("Remove").on_hover_text("this condition").clicked() {
                        gone = Some(at);
                    }
                });
                if picked != condition.kind() {
                    *condition = condition_of(&picked, first_server);
                    rekey(fx.typed, "if", |i| (i != at).then_some(i));
                }
                let (kind, wrap) = (condition.kind(), !nests(condition));
                let mut own = fx.within(&format!("if{at}"), &format!("ONLY IF, condition {}", at + 1));
                fields(ui, ("if fields", at, kind), wrap, |ui| condition_fields(ui, &mut own, condition));
            }
            if let Some(at) = gone {
                rule.only_if.remove(at);
                rekey(fx.typed, "if", closed_up(at));
            }
            if ui.add_enabled(rule.only_if.len() < er::CONDITIONS_MOST, egui::Button::new("Add a condition")).clicked() {
                rule.only_if.push(condition_of("players", first_server));
            }
            ui.label(RichText::new("THEN (in order)").strong());
            step_list(ui, &mut fx, Steps::Then, &mut rule.then, &first_channel);
            if ui.add_enabled(rule.then.len() < er::STEPS_MOST, egui::Button::new("Add a step")).clicked() {
                rule.then.push(step_of("say", &first_channel));
            }
            ui.label(RichText::new("OTHERWISE (when the conditions don't hold)").strong());
            step_list(ui, &mut fx, Steps::Otherwise, &mut rule.otherwise, &first_channel);
            if ui.add_enabled(rule.otherwise.len() < er::STEPS_MOST, egui::Button::new("Add an OTHERWISE step")).on_hover_text("none needed: 0 to 8").clicked() {
                rule.otherwise.push(step_of("say", &first_channel));
            }
        }
        if now.differs(was) {
            ui.data_mut(|d| d.insert_temp(lined, now));
            ui.ctx().request_discard("the event rule form's blocks lined up");
            ui.ctx().request_repaint();
        }
        ui.horizontal_wrapped(|ui| {
            number(ui, "Not again for (s)", &mut draft.rule.cooldown, 0..=er::COOLDOWN_MOST);
            number(ui, "At most, an hour (0: no most)", &mut draft.rule.per_hour, 0..=er::PER_HOUR_MOST);
            let mut zone = draft.rule.zone.clone().unwrap_or_default();
            entry(ui, "Time zone", &mut zone, "this machine's (or Europe/London)", 200.0);
            draft.rule.zone = (!zone.trim().is_empty()).then_some(zone);
            // A rule that changes a live setting: its own restart switch (the host, 29 December 2026)
            if draft.rule.changes_live() {
                tick(ui, &mut draft.rule.reset_at_restart, "Put the live settings it changed back at the server's next restart");
            }
        });
        let saved = as_saved(&draft);
        let names = Names { servers: &servers, channels: &channels };
        for line in er::read::read_back(&saved, &names) {
            ui.label(RichText::new(line).color(look::colour(lore::Colour::Cyan)));
        }
        // A rule on the vote gate, where a server's file hasn't the gate on (the host adds it by hand)
        if let Some(note) = vergil::gate_note(&saved, &view.servers) {
            ui.label(RichText::new(note).color(red()));
        }
        // What's typed and doesn't read: the read-back above has the last that did
        for why in &unread {
            ui.label(RichText::new(capital(why)).color(red()));
        }
        let check = saved.clone().checked();
        if let Err(why) = &check {
            ui.label(RichText::new(capital(why)).color(red()));
        }
        ui.horizontal(|ui| {
            // An answer on its way: a second click would make a second rule (G6)
            if ui.add_enabled(check.is_ok() && unread.is_empty() && !gui.waiting(&Asked::Rules(true)), egui::Button::new("Save the rule")).clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Save { rule: saved.clone() } });
            }
            if ui.button("Close").clicked() {
                gui.rules.draft = None;
            }
        });
    });
    if gui.rules.draft.is_some() {
        gui.rules.draft = Some(draft);
    }
}

/// Sends an editor's request: its answer shows under [`KEY`].
fn send(gui: &mut Gui, request: Request) {
    gui.edit.said.remove(KEY);
    gui.edit.sure = None;
    gui.ask(request, Asked::Rules(true));
}

/// The dry run shown: what each step would say or do, then Send it once.
fn tried(gui: &mut Gui, ui: &mut Ui) {
    let Some(tried) = gui.rules.tried.clone() else { return };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(format!("A dry run of “{}” on {}: nothing was sent. It would:", tried.name, tried.server_name)).strong());
        for line in &tried.said {
            ui.label(format!("• {line}"));
        }
        ui.horizontal(|ui| {
            let send_it = ui.button(format!("Send it once on {}", tried.server_name)).on_hover_text("for real, exactly that, as a test run that never counts toward its limits");
            if send_it.clicked() {
                gui.rules.tried = None;
                send(gui, Request::EventRule { edit: RuleEdit::Send { trial: tried.trial } });
            }
            if ui.button("Close the dry run").clicked() {
                gui.rules.tried = None;
            }
        });
    });
}

/// Someone a mark or a counter names: their name as last seen, else the start of their player ID.
fn someone(name: &str, id: &str) -> String {
    if name.is_empty() { id.chars().take(8).collect() } else { name.to_owned() }
}

/// The rules' marks (each with how long it has left, and Lift, after a yes) and counters, as the view has them.
fn marks_and_counters(gui: &mut Gui, ui: &mut Ui, view: &RulesView) {
    let servers = view.server_names();
    let names = Names { servers: &servers, channels: &[] };
    let title = format!("Their marks and counters ({} marks, {} counters)", view.marks_kept, view.counters_kept);
    egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt("event marks").show(ui, |ui| {
        ui.label(RichText::new("Marks the rules have made, those running out last first:").color(look::DIM));
        if view.marks.is_empty() {
            ui.label(RichText::new("None now.").color(look::DIM));
        }
        for mark in &view.marks {
            let key = format!("mark:{}:{}:{}:{}", mark.mark, mark.player, mark.about, mark.server);
            let on = someone(&mark.player_name, &mark.player);
            let whom = if mark.about.is_empty() { format!("on {on}") } else { format!("on {on}, about {}", someone(&mark.about_name, &mark.about)) };
            let place = if mark.server == 0 { "on every server".to_owned() } else { format!("made for {}", names.server(mark.server)) };
            let left = mark.left.map_or_else(|| "for good".to_owned(), |s| format!("{} left", vergil::describe_time(s.max(1).unsigned_abs())));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(mark.mark.as_str()).strong());
                ui.label(whom.as_str());
                ui.label(RichText::new(format!("{place} · {left}")).color(look::DIM));
                if ui.small_button("Lift").on_hover_text("take this mark off now").clicked() {
                    let question = format!("Lift the mark {} {whom}? The rules read it as gone at once.", mark.mark);
                    let edit = RuleEdit::Unmark { mark: mark.mark.clone(), player: mark.player.clone(), about: mark.about.clone(), server: mark.server };
                    ask_first(gui, &key, KEY, question, Request::EventRule { edit });
                }
            });
            crate::editors::sure_and_said(gui, ui, &key);
        }
        if view.marks_kept > view.marks.len() {
            ui.label(RichText::new(format!("and {} more", view.marks_kept - view.marks.len())).color(look::DIM));
        }
        ui.label(RichText::new("Counters:").color(look::DIM));
        if view.counters.is_empty() {
            ui.label(RichText::new("None yet.").color(look::DIM));
        }
        for counter in &view.counters {
            let mut whose: Vec<String> = Vec::new();
            if !counter.player_name.is_empty() {
                whose.push(counter.player_name.clone());
            }
            if counter.server != 0 {
                whose.push(names.server(counter.server));
            }
            let whose = if whose.is_empty() { "for all".to_owned() } else { whose.join(" on ") };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(counter.counter.as_str()).strong());
                ui.label(RichText::new(whose).color(look::DIM));
                ui.label(counter.value.to_string());
            });
        }
        if view.counters_kept > view.counters.len() {
            ui.label(RichText::new(format!("and {} more", view.counters_kept - view.counters.len())).color(look::DIM));
        }
    });
}

/// The Moderation page's Event rules: the list, the form, the templates, the dry run, the last runs, and the marks and
/// counters.
pub(crate) fn event_rules(gui: &mut Gui, ui: &mut Ui, view: &RulesView) {
    ui.label(
        RichText::new(
            "WHEN something happens on a server, ONLY IF every condition holds, THEN its steps, in order: say, tell, post to Discord, show a panel, kick or mute (never staff, never moderation's), mark, count… OTHERWISE, its steps for when they don't hold. Never a ban.",
        )
        .small()
        .color(look::DIM),
    );
    ui.horizontal(|ui| {
        if ui.add_enabled(view.rules.len() < view.most, egui::Button::new("New rule")).clicked() {
            gui.rules.draft = Some(draft_of(EventRule::new("", Trigger::Join, vec![Step::TellPlayer { text: String::new() }])));
            gui.edit.said.remove(KEY);
        }
        let picked = templates::find(&gui.rules.template).map_or("pick one", |t| t.name);
        let mut key = gui.rules.template.clone();
        combo(ui, "template", "From a template", picked, 320.0, |ui| {
            for t in &templates::TEMPLATES {
                ui.selectable_value(&mut key, t.key.to_owned(), templates::label(t)).on_hover_text(format!("{} {}", t.about, templates::starts(t)));
            }
        });
        gui.rules.template = key;
        if let Some(template) = templates::find(&gui.rules.template)
            && ui.add_enabled(view.rules.len() < view.most, egui::Button::new("Open it")).on_hover_text(template.about).clicked()
        {
            // Its posts go to the first channel the bot can post in, to change in the form
            let channel = view.channels.first().map(|(id, _)| id.as_str());
            gui.rules.draft = Some(draft_of(template.rule(channel)));
            gui.edit.said.remove(KEY);
        }
    });
    form(gui, ui, view);
    tried(gui, ui);
    crate::editors::sure_and_said(gui, ui, KEY);
    if view.rules.is_empty() {
        ui.label(RichText::new("No event rules yet: start one from a template, or a new one.").color(look::DIM));
    }
    let up: Vec<(i64, String)> = view.servers.iter().filter(|s| s.up).map(|s| (s.id, s.name.clone())).collect();
    for (at, shown) in view.rules.iter().enumerate() {
        let rule = &shown.rule;
        // Each row its own place for what [`together`] measures (rows' drop-downs differ in width)
        ui.push_id(("event rule row", rule.id), |ui| ui.horizontal_wrapped(|ui| {
            let mut on = rule.on;
            if ui.checkbox(&mut on, RichText::new(rule.name.as_str()).strong()).on_hover_text("on: it fires; off: it's kept and never fires").changed() {
                send(gui, Request::EventRule { edit: RuleEdit::Switch { rule: rule.id, on } });
            }
            ui.label(RichText::new(format!("rule {}", rule.id)).small().color(look::DIM));
            if ui.button("Edit").clicked() {
                gui.rules.draft = Some(draft_of(rule.clone()));
                gui.edit.said.remove(KEY);
            }
            if ui.add_enabled(at > 0, egui::Button::new("Up").small()).on_hover_text("one place up the list").clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Move { rule: rule.id, up: true } });
            }
            if ui.add_enabled(at + 1 < view.rules.len(), egui::Button::new("Down").small()).on_hover_text("one place down the list").clicked() {
                send(gui, Request::EventRule { edit: RuleEdit::Move { rule: rule.id, up: false } });
            }
            if !up.is_empty() {
                let mut server = gui.rules.try_on.get(&rule.id).copied().filter(|s| up.iter().any(|(id, _)| id == s)).unwrap_or(up[0].0);
                let shown = up.iter().find(|(id, _)| *id == server).map(|(_, n)| n.clone()).unwrap_or_default();
                // Kept with its label: a long name wrapped the row between them (the editors' audit, 29 December 2026)
                pick(ui, ("try on", rule.id), "Try it on", shown, 120.0, |ui| {
                    for (id, name) in &up {
                        ui.selectable_value(&mut server, *id, name.as_str());
                    }
                });
                gui.rules.try_on.insert(rule.id, server);
                if ui.button("Try it").on_hover_text("what each step would say or do there now: nothing is sent").clicked() {
                    send(gui, Request::EventRule { edit: RuleEdit::Try { rule: rule.id, server } });
                }
            }
            if ui.button("Remove").clicked() {
                let question = format!("Remove “{}”? It's gone for good; what it did stays in its runs for 30 days. Turning it off keeps it.", rule.name);
                ask_first(gui, &format!("event:{}", rule.id), KEY, question, Request::EventRule { edit: RuleEdit::Remove { rule: rule.id } });
            }
        }));
        crate::editors::sure_and_said(gui, ui, &format!("event:{}", rule.id));
        ui.indent(("event rule", rule.id), |ui| {
            for line in &shown.read {
                ui.label(RichText::new(line.as_str()).color(look::DIM));
            }
            if let Some(note) = vergil::gate_note(rule, &view.servers) {
                ui.label(RichText::new(note).color(red()));
            }
        });
    }
    if up.is_empty() && !view.rules.is_empty() {
        ui.label(RichText::new("Trying a rule needs a server whose console is connected.").small().color(look::DIM));
    }
    for left in &view.left_out {
        ui.label(RichText::new(format!("Left out, the others in force: {} (rule {}): {}", left.name, left.id, left.why)).color(red()));
    }
    egui::CollapsingHeader::new(RichText::new(format!("Their last runs ({})", view.runs.len())).strong()).id_salt("event runs").show(ui, |ui| {
        if view.runs.is_empty() {
            ui.label(RichText::new("None yet.").color(look::DIM));
        }
        for run in &view.runs {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(gui.when(run.time)).monospace().color(look::DIM));
                ui.label(RichText::new(run.name.as_str()).strong());
                let how = match run.how.as_str() {
                    "dry" => " · Vergil's dry run there: only recorded",
                    "test" => " · sent once from a dry run",
                    _ => "",
                };
                ui.label(RichText::new(format!("on {}{how}", run.server)).color(look::DIM));
                let colour = if run.result.contains("refused") || run.result.contains("skipped") || run.result.contains("not ") { red() } else { green() };
                ui.label(RichText::new(run.result.as_str()).color(colour));
            });
        }
    });
    // Under the runs: opened, it moves nothing above it
    marks_and_counters(gui, ui, view);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_the_engine_has_is_offered_and_starts_as_that_kind() {
        let offered = |table: &[(&'static str, &'static str)]| table.iter().map(|(kind, _)| *kind).collect::<Vec<_>>();
        let (triggers, conditions, steps) = (offered(&TRIGGERS), offered(&CONDITIONS), offered(&STEPS));
        for kind in er::lines::TRIGGERS {
            assert!(triggers.contains(&kind), "the trigger {kind} is offered");
            assert_eq!(trigger_of(kind).kind(), kind);
        }
        // staff_off is staff_on's "nobody"
        for kind in er::lines::CONDITIONS.into_iter().filter(|k| *k != "staff_off") {
            assert!(conditions.contains(&kind), "the condition {kind} is offered");
            assert_eq!(condition_of(kind, 1).kind(), kind);
        }
        for kind in er::lines::STEPS {
            assert!(steps.contains(&kind), "the step {kind} is offered");
            assert_eq!(step_of(kind, "1").kind(), kind);
        }
        assert_eq!((triggers.len(), conditions.len(), steps.len()), (er::lines::TRIGGERS.len(), er::lines::CONDITIONS.len() - 1, er::lines::STEPS.len()), "and nothing else");
        let words = |table: &[(&'static str, &'static str)]| table.iter().map(|(_, said)| *said).collect::<std::collections::HashSet<_>>().len();
        assert_eq!((words(&TRIGGERS), words(&CONDITIONS), words(&STEPS)), (TRIGGERS.len(), CONDITIONS.len(), STEPS.len()), "each said its own way");
    }

    #[test]
    fn whats_typed_moves_with_its_block_and_goes_with_it() {
        let mut typed: BTreeMap<String, String> =
            [("if0/Kills", "1"), ("if1/Kills", "2"), ("if1o0/Kills", "3"), ("if2n/IDs", "4"), ("then1/For", "5"), ("when/Words", "6")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        rekey(&mut typed, "if", closed_up(1));
        let keys: Vec<&str> = typed.keys().map(String::as_str).collect();
        assert_eq!(keys, ["if0/Kills", "if1n/IDs", "then1/For", "when/Words"], "the second condition gone with its alternatives, the third closed up");
        rekey(&mut typed, "then", |i| Some(if i == 0 { 1 } else if i == 1 { 0 } else { i }));
        assert!(typed.contains_key("then0/For"));
        rekey(&mut typed, "if1o", |_| None);
        assert!(typed.contains_key("if1n/IDs"), "another list's left alone");
    }

    #[test]
    fn a_new_rule_that_kicks_mutes_or_reads_the_teams_says_why_it_starts_off() {
        let mut rule = EventRule::new("x", Trigger::Join, vec![Step::Kick { reason: "x".into() }]);
        assert_eq!(starts_off_why(&rule).unwrap(), "A rule that kicks players starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list.");
        rule.otherwise.push(Step::Mute { silence: Silence::Voice, seconds: None, reason: "x".into() });
        assert!(starts_off_why(&rule).unwrap().starts_with("A rule that kicks and mutes players starts off"));
        rule.only_if.push(Condition::TeamsUneven { gap: 2 });
        assert!(starts_off_why(&rule).unwrap().starts_with("A rule that reads uneven teams and kicks and mutes players starts off: check its gap"));
        rule.id = 3;
        assert_eq!(starts_off_why(&rule), None, "a rule changed keeps its on or off");
        assert_eq!(starts_off_why(&EventRule::new("x", Trigger::Join, vec![Step::Balance])), None);
        let night = EventRule::new("x", Trigger::Every { minutes: 30 }, vec![Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight: Some(10) }]);
        assert_eq!(starts_off_why(&night).unwrap(), "A rule that changes what plays, a live setting or a vote, or restarts the server starts off, so it's tried before it fires: keep it, try it on a server, then turn it on in the list.");
    }
}
