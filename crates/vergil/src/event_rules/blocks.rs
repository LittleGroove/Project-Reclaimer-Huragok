//! An event rule's blocks: its trigger (WHEN), its conditions (ONLY IF) and its steps (THEN), as data. Each is kept as
//! JSON with its `kind` and fields (`{"kind": "every", "minutes": 30}`); each checks its own fields and comes back
//! tidied (lists sorted and without repeats, words in lower case). The catalogue and why it's this one:
//! `design/rules-engine.md`.

use serde::{Deserialize, Serialize};

use super::clock::{self, Clock};
use super::parts::{Change, Counter, Silence, Someone, Span, Voice, Whom, tidy_name};
use super::play::{self, Game, VoteEnd};
use super::words;
use crate::rank::Rank;

/// The teams `team` takes (0.10.12).
pub const TEAMS: [&str; 8] = ["red", "blue", "green", "orange", "purple", "gold", "brown", "pink"];
/// The most messages a `say_in_turn` takes turns with.
pub const TURNS_MOST: usize = 20;

/// What starts a rule (WHEN).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// A player earns a medal: one of these (the game's names), or any (none listed).
    Medal {
        /// The medals, as the game shows them; none: any.
        #[serde(default)]
        medals: Vec<String>,
    },
    /// The first kill of a game seen from its start.
    FirstKill,
    /// A player's kills this game reach exactly this many.
    KillsReached {
        /// 1-500.
        kills: u32,
    },
    /// A player kills a teammate.
    Betrayal,
    /// The frame rate falls under this.
    FrameRateUnder {
        /// 5-59.
        fps: u32,
    },
    /// The frame rate is back to this or more.
    FrameRateBack {
        /// 5-60.
        fps: u32,
    },
    /// A player joins.
    Join,
    /// A player leaves.
    Leave,
    /// A vote is called: of this subject (its first word, as 0.10.12 says it: `kick`), or any.
    Vote {
        /// The subject's first word; none: any.
        #[serde(default)]
        subject: Option<String>,
    },
    /// A game starts.
    GameStart,
    /// A game ends, seen playing.
    GameEnd,
    /// A playlist server's ballot opens.
    Ballot,
    /// The server has been down this long (not stopped or restarted on purpose).
    Down {
        /// 15-3600.
        seconds: u32,
    },
    /// It's back after an outage a `down` rule said.
    Back,
    /// The count reaches the slots.
    Full,
    /// The count drops to 0.
    Empty,
    /// The count goes from under this to this or more.
    PlayersUpTo {
        /// 1-128.
        players: u32,
    },
    /// The count goes from this or more to under it.
    PlayersUnder {
        /// 1-128.
        players: u32,
    },
    /// Every so many minutes, each server's clock from when it was first seen up.
    Every {
        /// 1-10080.
        minutes: u32,
    },
    /// Each minute that matches five clock fields, in the rule's zone.
    At {
        /// Minute, hour, day of the month, month, day of the week.
        clock: String,
    },
    /// A player's chat line holding any of these words: whole words, disguises undone as automod's matcher undoes
    /// them (`word*` and `*word*` as it reads them). Never a strike: word rules stay moderation's.
    Chat {
        /// The words, as listed.
        words: Vec<String>,
        /// Only lines in this channel (`global` or `team`); none: any.
        #[serde(default)]
        channel: Option<String>,
    },
    /// A player's first time on any of the servers (Huragok has never seen them).
    FirstJoin,
    /// A player back after this many days or more away.
    BackAfter {
        /// 1-3650.
        days: u32,
    },
    /// A player joins under a name they've never been seen under (they've been seen before).
    NewName,
    /// A player has been on this server this long, once a visit.
    OnFor {
        /// 1-1440.
        minutes: u32,
    },
    /// A player dies (the kill's victim is the player; `{killer}` who killed them: nobody for a suicide).
    Death,
    /// A player dies by their own hand or the world's.
    Suicide,
    /// A player's team changes (from one `players` read to the next).
    TeamChanged,
    /// A player is given a rank: this one, or any.
    RankGiven {
        /// The rank; none: any.
        #[serde(default, with = "rank_word_or_none")]
        rank: Option<Rank>,
    },
    /// A player's rank is taken (back to none).
    RankTaken,
    /// A player links their Discord.
    Linked,
    /// The server's anti-cheat reports a player (its `cheat` event).
    Cheat,
    /// The Superintendent started the server (not a restart).
    ServerStarted,
    /// The Superintendent restarted it on purpose.
    ServerRestarted,
    /// A Project Reclaimer or mod update waits for the game's end there.
    UpdateWaiting,
    /// A rules' counter reaches this number (a count step's doing).
    Counter {
        /// The counter.
        counter: Counter,
        /// The number.
        value: i64,
    },
    /// A players' vote ends (the `vote` event's last state, R4): passed, failed or cancelled (none: any end), of this
    /// subject (its first word, as `kick`) or any. The player is its caller (none for one the console called).
    VoteEnded {
        /// How it ended; none: any end.
        #[serde(default)]
        state: Option<VoteEnd>,
        /// The subject's first word; none: any.
        #[serde(default)]
        subject: Option<String>,
    },
    /// The server turns a player away as they join (its `refused` event: their ID and the reason, `{reason}`).
    Refused,
    /// A team's score reaches this (`team_scores` in `players` and `status`, R6). `{team}` is the team.
    TeamScore {
        /// 1-100000.
        score: u32,
    },
    /// A poll is decided (its `decided` event, R5): won by this answer, or any outcome (none won included). `{answer}`
    /// is the answer that won.
    PollAnswered {
        /// The answer that won, as written in the poll (any case); none: any outcome.
        #[serde(default)]
        answer: Option<String>,
    },
    /// A player's call for a vote waits at the server's vote gate for an answer (R10): of this kind or any. The player
    /// is its caller, `{target}` whom a kick vote is against, both named by the event by their player IDs. Only on a
    /// server whose `dedicated.toml` has the gate on, added by hand (the host, 29 December 2026); a call no rule answers
    /// is allowed at once.
    VoteGate {
        /// The vote's kind (`kick`); none: any.
        #[serde(default)]
        subject: Option<String>,
    },
    // ---- tier B, behind the version guard ([`super::checked`]): bots and panels (`design/event-rules-bots-panels.md`)
    /// A `reclaimer-bot` joins the server's chat (its `bot_join` event, `{id, name}`: seen on 0.10.15, 29 December 2026):
    /// any bot, or the one by this name. A bot isn't a player: `{bot}` and `{bot_id}` say it, and no step or condition
    /// for a player goes with it.
    BotJoin {
        /// The bot's name, any case; none: any bot.
        #[serde(default)]
        name: Option<String>,
    },
    /// A bot leaves (`bot_leave`, `{id, name, reason?}`): `{reason}` is kicked, banned, lost its role, or left (it quit, went
    /// quiet, or the server stalled). Any bot, or the one by this name.
    BotLeave {
        /// The bot's name, any case; none: any bot.
        #[serde(default)]
        name: Option<String>,
    },
    /// A player presses a button on a panel (its `panel_press` event): any panel's, one panel's, or one button of it.
    /// The player is the presser; `{panel}` and `{button}` (the label). Its fields are ASSUMED (0.10.15 docs only, 29
    /// December 2026): nothing headless can press a panel, so a session with the host confirms them.
    PanelPress {
        /// The panel's id, any case; none: any panel.
        #[serde(default)]
        panel: Option<String>,
        /// The button's label, any case; none: any button.
        #[serde(default)]
        button: Option<String>,
    },
}

/// Where staff are looked for, or who's told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Every server.
    #[default]
    Any,
    /// The server the rule fired on.
    Here,
    /// Every server but that one.
    Others,
}

/// A server's state, for `server_is`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    /// Its console is signed in.
    Up,
    /// It isn't.
    Down,
    /// Up, with as many on as it has slots.
    Full,
    /// Up, with nobody on.
    Empty,
}

/// A day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Day {
    /// Monday.
    #[serde(rename = "mon")]
    Monday,
    /// Tuesday.
    #[serde(rename = "tue")]
    Tuesday,
    /// Wednesday.
    #[serde(rename = "wed")]
    Wednesday,
    /// Thursday.
    #[serde(rename = "thu")]
    Thursday,
    /// Friday.
    #[serde(rename = "fri")]
    Friday,
    /// Saturday.
    #[serde(rename = "sat")]
    Saturday,
    /// Sunday.
    #[serde(rename = "sun")]
    Sunday,
}

/// What must hold for a rule to go on (ONLY IF): all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    /// A server's count is in a range: this server's, or the one named.
    Players {
        /// The server named; none: the one the rule fired on.
        #[serde(default)]
        server: Option<i64>,
        /// 0-128.
        at_least: u32,
        /// 0-128, at least `at_least`.
        at_most: u32,
    },
    /// Someone of this rank or above is on (or, `on` false, nobody is) somewhere.
    StaffOn {
        /// The lowest rank that counts.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// Where.
        #[serde(default)]
        place: Place,
        /// On (true) or nobody on (false).
        on: bool,
    },
    /// The trigger's player has this rank (or above, with `or_above`).
    PlayerRank {
        /// The rank.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// This rank or any above it.
        or_above: bool,
    },
    /// The trigger's player's kills for each death this game, and kills.
    Kd {
        /// 0-100, to two decimal places.
        kd: f64,
        /// 0-500.
        kills: u32,
    },
    /// Today is one of these.
    Day {
        /// The days, Monday first.
        days: Vec<Day>,
    },
    /// Now is from one time to another (both included, wrapping past midnight).
    Time {
        /// HH:MM.
        from: String,
        /// HH:MM.
        to: String,
    },
    /// The server's frame rate is under this.
    FrameRateUnder {
        /// 5-60.
        fps: u32,
    },
    /// The map's name has these words in it.
    Map {
        /// Matched in any case.
        words: String,
    },
    /// The mode's name has these words in it.
    Mode {
        /// Matched in any case.
        words: String,
    },
    /// A server is in a state now.
    ServerIs {
        /// The server.
        server: i64,
        /// The state.
        state: ServerState,
    },
    /// This server's teams are uneven: the biggest team has at least `gap` players more than the smallest team with
    /// anyone on, as its last `players` read gives them (decided 4 December 2026). Never holds in a free-for-all,
    /// with fewer than two teams with players, or while anyone's team isn't known. A rule reading it starts off.
    TeamsUneven {
        /// [`GAP_LEAST`]-[`GAP_MOST`].
        gap: u32,
    },
    /// The condition doesn't hold.
    Not {
        /// Any condition but another `not`.
        condition: Box<Condition>,
    },
    /// At least one of these holds (one level: none of them is another `any_of`).
    AnyOf {
        /// 2 to [`ANY_OF_MOST`].
        conditions: Vec<Condition>,
    },
    /// The player's name is this, in any case; a `*` at either end matches anything there (`*halo*`).
    NameIs {
        /// As written.
        name: String,
    },
    /// The player's name holds these words, whole, in any case (`halo` is in "xX Halo Master", not in "Halone").
    NameHas {
        /// One or more words.
        words: String,
    },
    /// The player is one of these (their player IDs).
    PlayerId {
        /// 64 hex characters each, kept in lower case.
        ids: Vec<String>,
    },
    /// A rules' mark is on someone (or a pair) and hasn't run out.
    Marked {
        /// The mark's name.
        mark: String,
        /// Whom it's on.
        whom: Whom,
        /// Only a mark made on this server (else a mark made for every server, or this one).
        #[serde(default)]
        here: bool,
    },
    /// This is the player's first visit (to any of the servers).
    FirstTime,
    /// The player's visits, this one counted.
    Visits {
        /// 1 and up.
        span: Span,
    },
    /// The player was first seen at least this many days ago.
    KnownFor {
        /// 0-3650.
        days: u32,
    },
    /// The player has linked their Discord.
    Linked,
    /// The player is on this team now.
    Team {
        /// One of [`TEAMS`].
        team: String,
    },
    /// The player is alive now (in a game).
    Alive,
    /// The player's kills this game, as the server counts them.
    Kills {
        /// 0 and up.
        span: Span,
    },
    /// The player's deaths this game.
    Deaths {
        /// 0 and up.
        span: Span,
    },
    /// The player's betrayals this game.
    Betrayals {
        /// 0 and up.
        span: Span,
    },
    /// The player's suicides this game.
    Suicides {
        /// 0 and up.
        span: Span,
    },
    /// The player is muted on this server now (read only: a rule never lifts a mute).
    Muted,
    /// The player's strikes in force (read only: moderation's, never changed by a rule).
    Strikes {
        /// 0 and up.
        span: Span,
    },
    /// A rules' counter is in a range.
    Counter {
        /// The counter.
        counter: Counter,
        /// The range.
        span: Span,
    },
    /// A roll of 1-100 comes this or under.
    Chance {
        /// 1-99.
        percent: u32,
    },
    /// Today, in the rule's zone, is from one day of the year to another (both included, wrapping past New Year).
    Date {
        /// MM-DD.
        from: String,
        /// MM-DD.
        to: String,
    },
    /// The server's phase now (its `server_phase`).
    Phase {
        /// One of [`PHASES`].
        phase: String,
    },
    /// So many players are on a team now.
    TeamSize {
        /// One of [`TEAMS`].
        team: String,
        /// 0-128.
        span: Span,
    },
    /// For a vote: the rank of the player voted against.
    TargetRank {
        /// The rank.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// This rank or any above it.
        or_above: bool,
    },
    /// The player's service tag is this (`players`' `service_tag`, any case).
    Tag {
        /// 1 to 4 letters or digits.
        tag: String,
    },
    /// The player's device is one of these (`players`' `device`: a fingerprint, or none the server has for them).
    Device {
        /// Fingerprints as `players` gives them, or [`play::NO_DEVICE`].
        devices: Vec<String>,
    },
    /// A team's score now is in a range (`team_scores`, R6; a free-for-all has none).
    Score {
        /// One of [`TEAMS`].
        team: String,
        /// 0 and up.
        span: Span,
    },
    /// How far the leading team is ahead of the next (team games only, R6).
    ScoreGap {
        /// 0 and up.
        span: Span,
    },
    /// The next game's map or mode has these words (`status`' next game, R11; none known: it doesn't hold).
    NextIs {
        /// Matched in any case.
        words: String,
    },
}

/// The most conditions an `any_of` holds.
pub const ANY_OF_MOST: usize = 8;
/// The server's phases a `phase` condition names (0.10.12's `server_phase`).
pub const PHASES: [&str; 6] = ["lobby", "voting", "countdown", "loading", "in_game", "post_game"];
/// The chat channels a `chat` trigger names.
pub const CHANNELS: [&str; 2] = ["global", "team"];
/// The most IDs a `player_id` lists.
pub const IDS_MOST: usize = 64;
/// The most words a `chat` trigger lists.
pub const CHAT_WORDS_MOST: usize = 32;

/// The smallest gap between teams `teams_uneven` takes.
pub const GAP_LEAST: u32 = 1;
/// The biggest: 128 players, at least one on the smallest team.
pub const GAP_MOST: u32 = 127;

// A condition's one number with a fraction (`kd`) is always finite: checked on every save and load, and JSON has no
// NaN to read. So a condition is equal to itself, as `Eq` says.
impl Eq for Condition {}

/// Where a line is said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Where {
    /// The server the rule fired on.
    #[default]
    Here,
    /// Every server that's up.
    Every,
    /// Every server that's up but that one.
    Others,
    /// This one.
    Server(i64),
}

impl Serialize for Where {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Where::Here => serializer.serialize_str("here"),
            Where::Every => serializer.serialize_str("every"),
            Where::Others => serializer.serialize_str("others"),
            Where::Server(id) => serializer.serialize_i64(*id),
        }
    }
}

impl<'de> Deserialize<'de> for Where {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Where, D::Error> {
        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(word) => match word.as_str() {
                "here" => Ok(Where::Here),
                "every" => Ok(Where::Every),
                "others" => Ok(Where::Others),
                other => Err(serde::de::Error::custom(format!("`{other}` isn't where a line is said"))),
            },
            serde_json::Value::Number(n) => n.as_i64().map(Where::Server).ok_or_else(|| serde::de::Error::custom("a server is a whole number")),
            _ => Err(serde::de::Error::custom("where a line is said: here, every, others, or a server's number")),
        }
    }
}

/// What a rule does (THEN), in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// A line everyone reads, on the servers it names: in a colour of its own (`say --color`, R7), or the server's.
    Say {
        /// Where.
        #[serde(default)]
        to: Where,
        /// What.
        text: String,
        /// `#rrggbb`; none: the server's own colour for its lines.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// The next of these each time, in turn on each server (interval messages folded in).
    SayInTurn {
        /// Where.
        #[serde(default)]
        to: Where,
        /// The messages, 1 to [`TURNS_MOST`].
        texts: Vec<String>,
    },
    /// A private line for the trigger's player.
    TellPlayer {
        /// What.
        text: String,
    },
    /// A private line for each one on of this rank or above, wherever it names.
    TellStaff {
        /// The lowest rank told.
        #[serde(with = "rank_word")]
        rank: Rank,
        /// Where.
        #[serde(default)]
        place: Place,
        /// What.
        text: String,
    },
    /// The vote under way, cancelled.
    CancelVote,
    /// The teams shuffled (a lobby or a round).
    Shuffle,
    /// The trigger's player moved to a team.
    MovePlayer {
        /// One of [`TEAMS`].
        team: String,
    },
    /// The next step goes this much later.
    Wait {
        /// 1-300.
        seconds: u32,
    },
    /// A post in a Discord channel, through the bot.
    Post {
        /// The channel's id.
        channel: String,
        /// What.
        text: String,
    },
    /// The trigger's player kicked: the console's `kick <ID> 0 <reason>`, which keeps nobody out. Logged as a rule's;
    /// moderation never acts on it.
    Kick {
        /// Why, as the player is told.
        reason: String,
    },
    /// The trigger's player kicked and kept out this long, by the server (`kick <ID> <time> <reason>`): never Huragok's
    /// own list, and moderation never acts on it.
    KickFor {
        /// 1 and up.
        seconds: u32,
        /// Why.
        reason: String,
    },
    /// The trigger's player muted on this server (the console's `mute`). Skipped when they're muted already, so a
    /// rule never shortens a moderation mute; a rule never unmutes.
    Mute {
        /// What's silenced.
        #[serde(default)]
        silence: Silence,
        /// How long; none: as long as the server keeps it.
        #[serde(default)]
        seconds: Option<u32>,
        /// Why.
        reason: String,
    },
    /// One of these said to everyone, picked at random as it fires.
    SayRandom {
        /// Where.
        #[serde(default)]
        to: Where,
        /// 2 to [`TURNS_MOST`] messages.
        texts: Vec<String>,
    },
    /// A staff note on the player's record.
    Note {
        /// The note.
        text: String,
    },
    /// Team balance run once on this server, with its own guards (as `!balance`).
    Balance,
    /// A voice key switched on this server (as `!toggleglobal` does: the voice keys, B2), back by itself after the time.
    Voice {
        /// Which voice.
        voice: Voice,
        /// On or off.
        on: bool,
        /// Back after this many minutes; none: it stays.
        #[serde(default)]
        minutes: Option<u32>,
    },
    /// A rules' counter changed.
    Count {
        /// The counter.
        counter: Counter,
        /// How.
        change: Change,
    },
    /// A rules' mark put on someone (or a pair), for a time or for good.
    Mark {
        /// Its name.
        mark: String,
        /// Whom it's on.
        whom: Whom,
        /// How long; none: for good.
        #[serde(default)]
        seconds: Option<u32>,
        /// This server only (else every server).
        #[serde(default)]
        here: bool,
    },
    /// A rules' mark taken off.
    Unmark {
        /// Its name.
        mark: String,
        /// Whom it's on.
        whom: Whom,
        /// The one made for this server only (else the one for every server).
        #[serde(default)]
        here: bool,
    },
    // ---- tier B (`design/event-rules-next.md`): surfaces Huragok didn't use before, read as research R5-R7 found them
    /// A poll on this server (the console's `poll`, R5): its answers come back as `poll_answered` for rules to act on,
    /// never as a command the server runs (no answer has a `|`).
    Poll {
        /// How long it's open: [`play::POLL_SECONDS`].
        seconds: u32,
        /// The question.
        question: String,
        /// [`play::POLL_ANSWERS`] answers.
        answers: Vec<String>,
    },
    /// A Discord direct message to the trigger's player's linked account, from the bot (nothing for a player who hasn't
    /// linked, said in the run).
    Dm {
        /// What.
        text: String,
    },
    // ---- tier C: what D28 keeps out elsewhere, open to rules alone (the host, 26 December 2026), each behind the
    // version guard ([`super::checked`]) and starting off
    /// A `vote_gate` trigger's call let through (`votegate <call> allow`, R10).
    AllowVote,
    /// A `vote_gate` trigger's call turned down (`votegate <call> deny <reason>`, R10): nobody but its caller sees
    /// anything, they read the reason, and no caller's wait starts.
    DenyVote {
        /// What the caller reads.
        reason: String,
    },
    /// A vote called by the console (`startvote`, R9): one of [`play::START_VOTES`]; `kick` against the trigger's player
    /// (never staff).
    StartVote {
        /// What it's for.
        vote: String,
    },
    /// The vote under way passed (`passvote`, R9).
    PassVote,
    /// The next game set without ending this one (`nextmap`, R11), or the queue's first taken off (none: `nextmap
    /// clear`).
    NextMap {
        /// The game; none: clear.
        #[serde(default)]
        game: Option<Game>,
    },
    /// A game added to the next-game queue (`queue add`, R11).
    QueueAdd {
        /// The game.
        game: Game,
    },
    /// The next-game queue cleared (`queue clear`, R11).
    QueueClear,
    /// A game played now: set next, then this game ended (`nextmap` then `endgame`: the research saw `load` leave a game
    /// going, R11).
    Load {
        /// The game: a map and a mode.
        game: Game,
    },
    /// This game ended and the rotation's next played (`next`, R11: the queue stays as it is).
    Next,
    /// This game played again (`replay`, R11).
    Replay,
    /// The round ended (`endround`).
    EndRound,
    /// The game ended, its scores as they stand (`endgame`, R11).
    EndGame,
    /// A Forge switch on a Forge game (`mapswitch`, R12): the server checks nothing, so Huragok checks the value.
    Forge {
        /// One of [`play::FORGE_SWITCHES`].
        switch: String,
        /// Checked by [`play::forge_value`].
        value: String,
    },
    /// The server's name, live (`servername`, R13), its placeholders filled.
    ServerName {
        /// The name.
        text: String,
    },
    /// The ping limit, live (`maxping`, R13).
    MaxPing {
        /// Milliseconds; none: no limit.
        #[serde(default)]
        ms: Option<u32>,
    },
    /// The players dealt into so many teams, live (`teamcount`, R13).
    TeamCount {
        /// [`play::TEAM_COUNT`].
        teams: u32,
    },
    /// Whether new players get in, live (`joins open|closed`, R13).
    Joins {
        /// Open (else closed).
        open: bool,
    },
    /// A playlist weight, live (`weight`, R13): a map's, a game type's, or a map in a mode's.
    Weight {
        /// One of [`play::WEIGHT_OF`].
        of: String,
        /// The map's or the game type's name.
        name: String,
        /// The mode, for a map in a mode (`of` `game`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        /// 0 through [`play::WEIGHT_MOST`]; none: back to the file's (`reset`).
        #[serde(default)]
        weight: Option<u32>,
    },
    /// The server's state saved (`state save`, R14).
    SaveState,
    /// The Forge map being played saved (`forge save`, R14), always as `rule-<name>` so it never writes over the host's.
    SaveForge {
        /// Its name, without the `rule-` Huragok puts before it; none: the date and time.
        #[serde(default)]
        name: Option<String>,
    },
    /// The server restarted once nobody is on, through the Superintendent (D41: `dedicated check`, then `state save`), as
    /// a restart on purpose.
    RestartWhenEmpty,
    /// The server restarted once this game ends, through the Superintendent, as a restart on purpose.
    RestartAfterGame,
    // ---- tier B again, behind the version guard: panels (`design/event-rules-bots-panels.md` Q5, seen on 0.10.15)
    /// A panel on every player's screen on this server (the console's `panel show`): a title, up to 4 lines, up to 6
    /// buttons, a progress bar, a slot, a colour, how long it stays. **Its buttons are labels only, never a command**: a
    /// button's command would run with the presser's whole role, outside every rule safety; a press comes back as
    /// `panel_press` for rules to act on. It changes nothing about the game, so it's tier B and doesn't start off.
    Panel {
        /// One word of letters, digits, `-` and `_` ([`play::PANEL_ID_MOST`] at most).
        id: String,
        /// One line ([`play::PANEL_TITLE_MOST`] at most), placeholders filled.
        title: String,
        /// 0 to [`play::PANEL_LINES_MOST`] lines, placeholders filled.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<String>,
        /// 0 to [`play::PANEL_BUTTONS_MOST`] labels (1 to [`play::PANEL_LABEL_MOST`] characters, never a `=`),
        /// placeholders filled.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<String>,
        /// 0-100, `{count:<name>}` (clamped 0-100 as it fires), or `off`; none: no bar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
        /// One of [`play::PANEL_SLOTS`]; none: the server's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<String>,
        /// `#rrggbb` or `off`; none: the server's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// How long it shows, seconds (0: until it's hidden); none: the server's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout: Option<u32>,
    },
    /// A panel showing on this server changed (`panel update`): only the parts given (lines, buttons, progress, slot,
    /// colour, how long), the rest as they are. Its buttons are labels only, as a panel's.
    PanelUpdate {
        /// The panel's id.
        id: String,
        /// Its lines now; none given: as they are.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<String>,
        /// Its buttons now; none given: as they are.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<String>,
        /// Its progress now (`off`: no bar); none: as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
        /// Its slot now; none: as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<String>,
        /// Its colour now (`off`: the server's); none: as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// How long it shows from now (0: until it's hidden); none: as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout: Option<u32>,
    },
    /// A panel taken off every player's screen on this server (`panel hide`).
    PanelHide {
        /// The panel's id.
        id: String,
    },
}

/// A range check, in words.
fn within(what: &str, value: u32, low: u32, high: u32) -> Result<(), String> {
    if value < low || value > high {
        return Err(format!("{what} goes from {low} to {high}, not {value}"));
    }
    Ok(())
}

/// The trigger's kinds that are moments (a cooldown of 0 and 120 an hour by default); the rest are states (30 s, 60).
fn moment(trigger: &Trigger) -> bool {
    matches!(
        trigger,
        Trigger::Medal { .. }
            | Trigger::FirstKill
            | Trigger::KillsReached { .. }
            | Trigger::Join
            | Trigger::Leave
            | Trigger::Vote { .. }
            | Trigger::GameStart
            | Trigger::GameEnd
            | Trigger::Ballot
            | Trigger::Every { .. }
            | Trigger::At { .. }
            | Trigger::Chat { .. }
            | Trigger::FirstJoin
            | Trigger::BackAfter { .. }
            | Trigger::NewName
            | Trigger::OnFor { .. }
            | Trigger::Death
            | Trigger::Suicide
            | Trigger::TeamChanged
            | Trigger::RankGiven { .. }
            | Trigger::RankTaken
            | Trigger::Linked
            | Trigger::Cheat
            | Trigger::ServerStarted
            | Trigger::ServerRestarted
            | Trigger::UpdateWaiting
            | Trigger::Counter { .. }
            | Trigger::VoteEnded { .. }
            | Trigger::Refused
            | Trigger::TeamScore { .. }
            | Trigger::PollAnswered { .. }
            | Trigger::VoteGate { .. }
            | Trigger::BotJoin { .. }
            | Trigger::BotLeave { .. }
            | Trigger::PanelPress { .. }
    )
}

/// A vote's subject (its first word, as `kick`), tidied: none for any.
fn vote_subject(subject: Option<String>) -> Result<Option<String>, String> {
    let subject = subject.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty() && s != "any");
    if let Some(word) = &subject
        && (word.len() > 24 || !word.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
    {
        return Err(format!("a vote's subject is one word of letters (as `kick`), not `{word}`"));
    }
    Ok(subject)
}

impl Trigger {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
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

    /// Whether it's a bot's (`bot_join`, `bot_leave`): a bot isn't a player, so nothing for a player goes with it.
    pub fn is_bot(&self) -> bool {
        matches!(self, Trigger::BotJoin { .. } | Trigger::BotLeave { .. })
    }

    /// Whom it carries besides its player: a vote's target, a kill's killer and victim (a death's too).
    pub fn carries(&self, someone: Someone) -> bool {
        match someone {
            Someone::Player => self.has_player(),
            Someone::Target => matches!(self, Trigger::Vote { .. } | Trigger::VoteGate { .. } | Trigger::VoteEnded { .. }),
            Someone::Killer | Someone::Victim => {
                matches!(self, Trigger::FirstKill | Trigger::KillsReached { .. } | Trigger::Betrayal | Trigger::Death | Trigger::Suicide)
            }
        }
    }

    /// The cooldown and the most an hour a rule with this trigger has unless it says.
    pub fn default_limits(&self) -> (u32, u32) {
        if moment(self) { (0, 120) } else { (30, 60) }
    }

    /// Whether it carries a player (`{player}`, the player conditions and steps).
    pub fn has_player(&self) -> bool {
        match self {
            Trigger::Counter { counter, .. } => counter.of.per_player(),
            _ => matches!(
                self,
                Trigger::Medal { .. }
                    | Trigger::FirstKill
                    | Trigger::KillsReached { .. }
                    | Trigger::Betrayal
                    | Trigger::Join
                    | Trigger::Leave
                    | Trigger::Vote { .. }
                    | Trigger::Chat { .. }
                    | Trigger::FirstJoin
                    | Trigger::BackAfter { .. }
                    | Trigger::NewName
                    | Trigger::OnFor { .. }
                    | Trigger::Death
                    | Trigger::Suicide
                    | Trigger::TeamChanged
                    | Trigger::RankGiven { .. }
                    | Trigger::RankTaken
                    | Trigger::Linked
                    | Trigger::Cheat
                    | Trigger::VoteEnded { .. }
                    | Trigger::Refused
                    | Trigger::VoteGate { .. }
                    | Trigger::PanelPress { .. }
            ),
        }
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Trigger, String> {
        Ok(match self {
            Trigger::Medal { medals } => {
                let known = stats::medals::names();
                let mut tidy: Vec<String> = Vec::new();
                for medal in medals {
                    let Some(name) = known.iter().find(|name| name.eq_ignore_ascii_case(medal.trim())) else {
                        return Err(format!("`{}` isn't a medal Huragok says (it says {})", medal.trim(), known.join(", ")));
                    };
                    if !tidy.iter().any(|t| t == name) {
                        tidy.push((*name).to_owned());
                    }
                }
                tidy.sort_by_key(|name| known.iter().position(|k| k == name));
                Trigger::Medal { medals: tidy }
            }
            Trigger::KillsReached { kills } => {
                within("kills", kills, 1, 500)?;
                Trigger::KillsReached { kills }
            }
            Trigger::FrameRateUnder { fps } => {
                within("a frame rate to fall under", fps, 5, 59)?;
                Trigger::FrameRateUnder { fps }
            }
            Trigger::FrameRateBack { fps } => {
                within("a frame rate to be back at", fps, 5, 60)?;
                Trigger::FrameRateBack { fps }
            }
            Trigger::Vote { subject } => Trigger::Vote { subject: vote_subject(subject)? },
            Trigger::VoteGate { subject } => Trigger::VoteGate { subject: vote_subject(subject)? },
            Trigger::VoteEnded { state, subject } => Trigger::VoteEnded { state, subject: vote_subject(subject)? },
            Trigger::TeamScore { score } => {
                within("a team's score", score, 1, 100_000)?;
                Trigger::TeamScore { score }
            }
            Trigger::PollAnswered { answer } => {
                let answer = answer.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("any"));
                Trigger::PollAnswered { answer: answer.map(|a| play::poll_answer(&a)).transpose().map_err(|why| format!("the answer that won: {why}"))? }
            }
            Trigger::Down { seconds } => {
                within("seconds down", seconds, 15, 3600)?;
                Trigger::Down { seconds }
            }
            Trigger::PlayersUpTo { players } => {
                within("players", players, 1, 128)?;
                Trigger::PlayersUpTo { players }
            }
            Trigger::PlayersUnder { players } => {
                within("players", players, 1, 128)?;
                Trigger::PlayersUnder { players }
            }
            Trigger::Every { minutes } => {
                within("minutes", minutes, 1, 10080)?;
                Trigger::Every { minutes }
            }
            Trigger::At { clock } => {
                Clock::parse(&clock)?;
                Trigger::At { clock: clock::tidy(&clock) }
            }
            Trigger::Chat { words, channel } => {
                let mut tidy: Vec<String> = Vec::new();
                for word in words.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()) {
                    if word.chars().count() > 40 || word.chars().any(words::hidden) || word.trim_matches('*').trim().is_empty() {
                        return Err(format!("a chat word is up to 40 characters, letters and the like (a * at either end), not `{word}`"));
                    }
                    if !tidy.contains(&word) {
                        tidy.push(word);
                    }
                }
                if tidy.is_empty() || tidy.len() > CHAT_WORDS_MOST {
                    return Err(format!("a chat trigger lists 1 to {CHAT_WORDS_MOST} words (as gg, good game)"));
                }
                let channel = channel.map(|c| c.trim().to_lowercase()).filter(|c| !c.is_empty() && c != "any");
                if let Some(c) = &channel
                    && !CHANNELS.contains(&c.as_str())
                {
                    return Err(format!("a chat channel is {}, not `{c}`", CHANNELS.join(" or ")));
                }
                Trigger::Chat { words: tidy, channel }
            }
            Trigger::BackAfter { days } => {
                within("days away", days, 1, 3650)?;
                Trigger::BackAfter { days }
            }
            Trigger::OnFor { minutes } => {
                within("minutes on", minutes, 1, 1440)?;
                Trigger::OnFor { minutes }
            }
            Trigger::RankGiven { rank: Some(Rank::Player) } => return Err("a rank given is member or above (a rank taken is rank_taken)".to_owned()),
            Trigger::BotJoin { name } => Trigger::BotJoin { name: play::bot_name(name.as_deref())? },
            Trigger::BotLeave { name } => Trigger::BotLeave { name: play::bot_name(name.as_deref())? },
            Trigger::PanelPress { panel, button } => {
                let any = |w: &Option<String>| w.as_deref().map(str::trim).is_none_or(|w| w.is_empty() || w.eq_ignore_ascii_case("any"));
                let panel = if any(&panel) { None } else { panel.as_deref().map(play::panel_id).transpose().map_err(|why| format!("the panel: {why}"))? };
                let button = if any(&button) { None } else { button.as_deref().map(play::panel_label).transpose().map_err(|why| format!("the button: {why}"))? };
                if panel.is_none() && button.is_some() {
                    return Err("a button is named after its panel: panel_press <panel id> <button label>".to_owned());
                }
                Trigger::PanelPress { panel, button }
            }
            Trigger::Counter { counter, value } => Trigger::Counter { counter: counter.checked()?, value },
            other => other,
        })
    }

    /// Whether its firings come from a rule's own count step (one firing a counter trigger never fires another: a
    /// counter can't loop rules on each other).
    pub fn from_a_count(&self) -> bool {
        matches!(self, Trigger::Counter { .. })
    }
}

/// HH:MM, as minutes into the day.
pub fn minutes_of(text: &str) -> Result<u32, String> {
    let wrong = || format!("a time is HH:MM, from 00:00 to 23:59, not `{text}`");
    let (h, m) = text.trim().split_once(':').ok_or_else(wrong)?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| wrong())?, m.parse().map_err(|_| wrong())?);
    if h > 23 || m > 59 || text.trim().len() > 5 {
        return Err(wrong());
    }
    Ok(h * 60 + m)
}

impl Condition {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
            Condition::Players { .. } => "players",
            Condition::StaffOn { .. } => "staff_on",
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

    /// The servers it names.
    pub fn servers(&self) -> Vec<i64> {
        match self {
            Condition::Players { server: Some(id), .. } | Condition::ServerIs { server: id, .. } => vec![*id],
            Condition::Not { condition } => condition.servers(),
            Condition::AnyOf { conditions } => conditions.iter().flat_map(Condition::servers).collect(),
            _ => Vec::new(),
        }
    }

    /// Whom of the trigger's it reads (a rule's trigger must carry them).
    pub fn reads(&self) -> Vec<Someone> {
        match self {
            Condition::PlayerRank { .. }
            | Condition::Kd { .. }
            | Condition::NameIs { .. }
            | Condition::NameHas { .. }
            | Condition::PlayerId { .. }
            | Condition::FirstTime
            | Condition::Visits { .. }
            | Condition::KnownFor { .. }
            | Condition::Linked
            | Condition::Team { .. }
            | Condition::Alive
            | Condition::Kills { .. }
            | Condition::Deaths { .. }
            | Condition::Betrayals { .. }
            | Condition::Suicides { .. }
            | Condition::Muted
            | Condition::Strikes { .. }
            | Condition::Tag { .. }
            | Condition::Device { .. } => vec![Someone::Player],
            Condition::Marked { whom, .. } => whom.names().collect(),
            Condition::Counter { counter, .. } => match counter.of {
                super::parts::CounterOf::Each(someone) => vec![someone],
                _ => Vec::new(),
            },
            Condition::TargetRank { .. } => vec![Someone::Target],
            Condition::Not { condition } => condition.reads(),
            Condition::AnyOf { conditions } => conditions.iter().flat_map(Condition::reads).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether it's about the trigger's player (who they are, what they've done, a mark on them): what a rule that
    /// kicks, mutes or moves a player must have (safety 2), so `WHEN join THEN kick` alone is refused. Inside `not` or
    /// `any_of` it still counts: every alternative must be about the player for an `any_of` to.
    pub fn about_player(&self) -> bool {
        match self {
            Condition::Not { condition } => condition.about_player(),
            Condition::AnyOf { conditions } => !conditions.is_empty() && conditions.iter().all(Condition::about_player),
            Condition::Chance { .. } => false,
            other => other.reads().contains(&Someone::Player),
        }
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Condition, String> {
        Ok(match self {
            Condition::Players { server, at_least, at_most } => {
                within("at least", at_least, 0, 128)?;
                within("at most", at_most, 0, 128)?;
                if at_least > at_most {
                    return Err(format!("at least {at_least} and at most {at_most} players can't both hold"));
                }
                Condition::Players { server, at_least, at_most }
            }
            Condition::Kd { kd, kills } => {
                if !kd.is_finite() || !(0.0..=100.0).contains(&kd) {
                    return Err(format!("kills for each death goes from 0 to 100, not {kd}"));
                }
                within("kills", kills, 0, 500)?;
                Condition::Kd { kd: (kd * 100.0).round() / 100.0, kills }
            }
            Condition::Day { mut days } => {
                days.sort();
                days.dedup();
                if days.is_empty() {
                    return Err("name a day at least".to_owned());
                }
                Condition::Day { days }
            }
            Condition::Time { from, to } => {
                let (a, b) = (minutes_of(&from)?, minutes_of(&to)?);
                Condition::Time { from: format!("{:02}:{:02}", a / 60, a % 60), to: format!("{:02}:{:02}", b / 60, b % 60) }
            }
            Condition::FrameRateUnder { fps } => {
                within("a frame rate", fps, 5, 60)?;
                Condition::FrameRateUnder { fps }
            }
            Condition::Map { words } | Condition::Mode { words } if words.chars().count() > 40 || words.chars().any(words::hidden) => {
                return Err("a map's or mode's words are one line of 40 characters at most".to_owned());
            }
            Condition::Map { words } => Condition::Map { words: words.trim().to_owned() },
            Condition::Mode { words } => Condition::Mode { words: words.trim().to_owned() },
            Condition::TeamsUneven { gap } => {
                within("a gap between the teams", gap, GAP_LEAST, GAP_MOST)?;
                Condition::TeamsUneven { gap }
            }
            Condition::Not { condition } => match *condition {
                Condition::Not { .. } => return Err("`not not` says nothing: write the condition itself".to_owned()),
                inner => Condition::Not { condition: Box::new(inner.checked()?) },
            },
            Condition::AnyOf { conditions } => {
                if conditions.len() < 2 || conditions.len() > ANY_OF_MOST {
                    return Err(format!("any_of holds 2 to {ANY_OF_MOST} conditions, each on its own `or` line"));
                }
                let mut tidy = Vec::new();
                for (n, condition) in conditions.into_iter().enumerate() {
                    let nested = matches!(&condition, Condition::AnyOf { .. }) || matches!(&condition, Condition::Not { condition } if matches!(**condition, Condition::AnyOf { .. }));
                    if nested {
                        return Err("an any_of is one level: no any_of inside another".to_owned());
                    }
                    tidy.push(condition.checked().map_err(|why| format!("or {}: {why}", n + 1))?);
                }
                Condition::AnyOf { conditions: tidy }
            }
            Condition::NameIs { name } => {
                let name = name.trim().to_owned();
                if name.trim_matches('*').trim().is_empty() || name.chars().count() > 40 || name.chars().any(words::hidden) {
                    return Err("a name is one line of 40 characters at most (a * at either end matches anything there)".to_owned());
                }
                if name.trim_matches('*').contains('*') {
                    return Err(format!("a * goes only at either end of a name, not in its middle: `{name}`"));
                }
                Condition::NameIs { name }
            }
            Condition::NameHas { words } => {
                let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
                if words.is_empty() || words.chars().count() > 40 || words.chars().any(super::words::hidden) {
                    return Err("a name's words are one line of 40 characters at most".to_owned());
                }
                Condition::NameHas { words }
            }
            Condition::PlayerId { ids } => {
                let mut tidy: Vec<String> = Vec::new();
                for id in ids.iter().map(|id| id.trim().to_lowercase()).filter(|id| !id.is_empty()) {
                    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!("a player ID is 64 hex characters (0-9, a-f), as players and the record show it, not `{id}`"));
                    }
                    if !tidy.contains(&id) {
                        tidy.push(id);
                    }
                }
                if tidy.is_empty() || tidy.len() > IDS_MOST {
                    return Err(format!("player_id lists 1 to {IDS_MOST} player IDs"));
                }
                Condition::PlayerId { ids: tidy }
            }
            Condition::Marked { mark, whom, here } => Condition::Marked { mark: tidy_name("mark", &mark)?, whom, here },
            Condition::Visits { span } => Condition::Visits { span: span.checked("visits", 1, 1_000_000)? },
            Condition::KnownFor { days } => {
                within("days known", days, 0, 3650)?;
                Condition::KnownFor { days }
            }
            Condition::Team { team } => Condition::Team { team: team_word(&team)? },
            Condition::Kills { span } => Condition::Kills { span: span.checked("kills", 0, 10_000)? },
            Condition::Deaths { span } => Condition::Deaths { span: span.checked("deaths", 0, 10_000)? },
            Condition::Betrayals { span } => Condition::Betrayals { span: span.checked("betrayals", 0, 10_000)? },
            Condition::Suicides { span } => Condition::Suicides { span: span.checked("suicides", 0, 10_000)? },
            Condition::Strikes { span } => Condition::Strikes { span: span.checked("strikes", 0, 1000)? },
            Condition::Counter { counter, span } => Condition::Counter { counter: counter.checked()?, span: span.checked("a counter", i64::MIN, i64::MAX)? },
            Condition::Chance { percent } => {
                within("a chance", percent, 1, 99)?;
                Condition::Chance { percent }
            }
            Condition::Date { from, to } => {
                let (a, b) = (day_of_year(&from)?, day_of_year(&to)?);
                Condition::Date { from: format!("{:02}-{:02}", a.0, a.1), to: format!("{:02}-{:02}", b.0, b.1) }
            }
            Condition::Phase { phase } => {
                let phase = phase.trim().to_lowercase().replace('-', "_");
                if !PHASES.contains(&phase.as_str()) {
                    return Err(format!("a phase is one of {}, not `{phase}`", PHASES.join(", ")));
                }
                Condition::Phase { phase }
            }
            Condition::TeamSize { team, span } => Condition::TeamSize { team: team_word(&team)?, span: span.checked("a team's size", 0, 128)? },
            Condition::Tag { tag } => Condition::Tag { tag: play::tag(&tag)? },
            Condition::Device { devices } => {
                let mut tidy: Vec<String> = Vec::new();
                for device in devices.iter().map(|d| d.trim()).filter(|d| !d.is_empty()) {
                    let device = play::device(device)?;
                    if !tidy.iter().any(|d| d.eq_ignore_ascii_case(&device)) {
                        tidy.push(device);
                    }
                }
                if tidy.is_empty() || tidy.len() > IDS_MOST {
                    return Err(format!("device lists 1 to {IDS_MOST} fingerprints (or none)"));
                }
                Condition::Device { devices: tidy }
            }
            Condition::Score { team, span } => Condition::Score { team: team_word(&team)?, span: span.checked("a team's score", 0, 100_000)? },
            Condition::ScoreGap { span } => Condition::ScoreGap { span: span.checked("a lead", 0, 100_000)? },
            Condition::NextIs { words } => {
                let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
                if words.is_empty() || words.chars().count() > 40 || words.chars().any(super::words::hidden) {
                    return Err("what's next is one line of 40 characters at most (a map's or a mode's words)".to_owned());
                }
                Condition::NextIs { words }
            }
            other => other,
        })
    }
}

/// A team's word, checked: one of [`TEAMS`], in lower case.
fn team_word(team: &str) -> Result<String, String> {
    let team = team.trim().to_lowercase();
    if !TEAMS.contains(&team.as_str()) {
        return Err(format!("a team is one of {}, not `{team}`", TEAMS.join(", ")));
    }
    Ok(team)
}

/// A day of the year as MM-DD (any year's: 02-29 is a day), as its month and day.
pub fn day_of_year(text: &str) -> Result<(u8, u8), String> {
    let wrong = || format!("a date is MM-DD, as 12-24, not `{}`", text.trim());
    let (m, d) = text.trim().split_once('-').ok_or_else(wrong)?;
    let (m, d): (u8, u8) = (m.trim().parse().map_err(|_| wrong())?, d.trim().parse().map_err(|_| wrong())?);
    let most = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 29,
        _ => return Err(wrong()),
    };
    if d == 0 || d > most {
        return Err(wrong());
    }
    Ok((m, d))
}

impl Step {
    /// Its kind, as kept.
    pub fn kind(&self) -> &'static str {
        match self {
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

    /// Whether it needs the trigger's player.
    pub fn needs_player(&self) -> bool {
        matches!(self, Step::TellPlayer { .. } | Step::MovePlayer { .. } | Step::Kick { .. } | Step::KickFor { .. } | Step::Mute { .. } | Step::Note { .. } | Step::Dm { .. })
            || self.votes_on_player()
    }

    /// Whether it calls a kick vote on the trigger's player (`start_vote kick`).
    pub fn votes_on_player(&self) -> bool {
        matches!(self, Step::StartVote { vote } if vote == "kick")
    }

    /// Whether it changes a live setting (`server_name`, `max_ping`, `team_count`, `joins`, `weight`): its rule's restart
    /// switch says whether it goes back at the server's next start or restart (the host, 29 December 2026).
    pub fn live(&self) -> bool {
        matches!(self, Step::ServerName { .. } | Step::MaxPing { .. } | Step::TeamCount { .. } | Step::Joins { .. } | Step::Weight { .. })
    }

    /// Whether it answers a `vote_gate` trigger's call.
    pub fn answers_gate(&self) -> bool {
        matches!(self, Step::AllowVote | Step::DenyVote { .. })
    }

    /// Whether it restarts the server.
    pub fn restarts(&self) -> bool {
        matches!(self, Step::RestartWhenEmpty | Step::RestartAfterGame)
    }

    /// Whether it's tier C: on the version guard ([`super::checked`]), starting off. Tier B's panels are on the guard too,
    /// and don't start off.
    pub fn tier_c(&self) -> bool {
        super::checked::tier_c(self.kind())
    }

    /// Whom of the trigger's it names (a rule's trigger must carry them).
    pub fn reads(&self) -> Vec<Someone> {
        match self {
            Step::Mark { whom, .. } | Step::Unmark { whom, .. } => whom.names().collect(),
            Step::Count { counter, .. } => match counter.of {
                super::parts::CounterOf::Each(someone) => vec![someone],
                _ => Vec::new(),
            },
            step if step.needs_player() => vec![Someone::Player],
            _ => Vec::new(),
        }
    }

    /// Whether it acts on the trigger's player in game: kicks, mutes or moves them. A rule with one needs a condition
    /// about the player (safety 2), and never acts on staff (safety 1).
    pub fn acts_on_player(&self) -> bool {
        matches!(self, Step::Kick { .. } | Step::KickFor { .. } | Step::Mute { .. } | Step::MovePlayer { .. }) || self.votes_on_player()
    }

    /// Whether a new rule with it starts off, to be tried before it fires (safety 3): a kick or a mute, and every tier C
    /// step.
    pub fn starts_off(&self) -> bool {
        matches!(self, Step::Kick { .. } | Step::KickFor { .. } | Step::Mute { .. }) || self.tier_c()
    }

    /// The servers it names.
    pub fn servers(&self) -> Vec<i64> {
        match self {
            Step::Say { to: Where::Server(id), .. } | Step::SayInTurn { to: Where::Server(id), .. } | Step::SayRandom { to: Where::Server(id), .. } => vec![*id],
            _ => Vec::new(),
        }
    }

    /// Itself checked and tidied, or what's wrong.
    pub fn checked(self) -> Result<Step, String> {
        Ok(match self {
            Step::Say { to, text, color } => Step::Say { to, text: words::message(&text)?, color: color.map(|c| play::colour(&c)).transpose()? },
            Step::SayInTurn { to, texts } => {
                if texts.is_empty() || texts.len() > TURNS_MOST {
                    return Err(format!("taking turns needs 1 to {TURNS_MOST} messages, not {}", texts.len()));
                }
                Step::SayInTurn { to, texts: texts.iter().map(|t| words::message(t)).collect::<Result<_, _>>()? }
            }
            Step::TellPlayer { text } => Step::TellPlayer { text: words::message(&text)? },
            Step::TellStaff { rank, place, text } => Step::TellStaff { rank, place, text: words::message(&text)? },
            Step::MovePlayer { team } => {
                let team = team.trim().to_lowercase();
                if !TEAMS.contains(&team.as_str()) {
                    return Err(format!("a team is one of {}, not `{team}`", TEAMS.join(", ")));
                }
                Step::MovePlayer { team }
            }
            Step::Wait { seconds } => {
                within("a wait's seconds", seconds, 1, 300)?;
                Step::Wait { seconds }
            }
            Step::Post { channel, text } => {
                let channel = channel.trim().to_owned();
                // Picked from the channels the bot can post in (stage 6), so its id: a number Discord gave it
                if channel.is_empty() {
                    return Err("a post needs its Discord channel: pick one the bot can post in".to_owned());
                }
                if channel.len() > 20 || !channel.chars().all(|c| c.is_ascii_digit()) {
                    return Err(format!("a Discord channel is picked from those the bot can post in (its id, up to 20 digits), not `{channel}`"));
                }
                Step::Post { channel, text: words::message(&text)? }
            }
            Step::Kick { reason } => Step::Kick { reason: words::message(&reason).map_err(|why| format!("a kick's reason: {why}"))? },
            Step::KickFor { seconds, reason } => {
                within("a kick's seconds", seconds, 1, LONGEST)?;
                Step::KickFor { seconds, reason: words::message(&reason).map_err(|why| format!("a kick's reason: {why}"))? }
            }
            Step::Mute { silence, seconds, reason } => {
                if let Some(seconds) = seconds {
                    within("a mute's seconds", seconds, 1, LONGEST)?;
                }
                Step::Mute { silence, seconds, reason: words::message(&reason).map_err(|why| format!("a mute's reason: {why}"))? }
            }
            Step::SayRandom { to, texts } => {
                if texts.len() < 2 || texts.len() > TURNS_MOST {
                    return Err(format!("saying one at random needs 2 to {TURNS_MOST} messages, not {}", texts.len()));
                }
                Step::SayRandom { to, texts: texts.iter().map(|t| words::message(t)).collect::<Result<_, _>>()? }
            }
            Step::Note { text } => Step::Note { text: words::message(&text)? },
            Step::Voice { voice, on, minutes } => {
                if let Some(minutes) = minutes {
                    within("a voice key's minutes", minutes, 1, 10_080)?;
                }
                Step::Voice { voice, on, minutes }
            }
            Step::Count { counter, change } => Step::Count { counter: counter.checked()?, change },
            Step::Mark { mark, whom, seconds, here } => {
                if let Some(seconds) = seconds {
                    within("a mark's seconds", seconds, 1, LONGEST)?;
                }
                Step::Mark { mark: tidy_name("mark", &mark)?, whom, seconds, here }
            }
            Step::Unmark { mark, whom, here } => Step::Unmark { mark: tidy_name("mark", &mark)?, whom, here },
            Step::Poll { seconds, question, answers } => {
                within("a poll's seconds", seconds, play::POLL_SECONDS.0, play::POLL_SECONDS.1)?;
                let question = words::message(&question).map_err(|why| format!("a poll's question: {why}"))?;
                let (least, most) = play::POLL_ANSWERS;
                if answers.len() < least || answers.len() > most {
                    return Err(format!("a poll has {least} to {most} answers, not {}", answers.len()));
                }
                Step::Poll { seconds, question, answers: answers.iter().map(|a| play::poll_answer(a)).collect::<Result<_, _>>()? }
            }
            Step::Dm { text } => Step::Dm { text: words::message(&text)? },
            Step::DenyVote { reason } => Step::DenyVote { reason: words::message(&reason).map_err(|why| format!("a denied call's reason: {why}"))? },
            Step::StartVote { vote } => {
                let vote = vote.trim().to_lowercase();
                if !play::START_VOTES.contains(&vote.as_str()) {
                    return Err(format!("a vote is one of {}, not `{vote}`", play::START_VOTES.join(", ")));
                }
                Step::StartVote { vote }
            }
            Step::NextMap { game } => Step::NextMap { game: game.map(Game::checked).transpose()? },
            Step::QueueAdd { game } => Step::QueueAdd { game: game.checked()? },
            Step::Load { game } => {
                if game.mode.is_none() {
                    return Err("load plays a map and a mode: write both (load Guardian Slayer)".to_owned());
                }
                Step::Load { game: game.checked()? }
            }
            Step::Forge { switch, value } => {
                let switch = switch.trim().to_lowercase();
                let value = play::forge_value(&switch, &value)?;
                Step::Forge { switch, value }
            }
            Step::ServerName { text } => Step::ServerName { text: words::message(&text).map_err(|why| format!("a server's name: {why}"))? },
            Step::MaxPing { ms } => {
                if let Some(ms) = ms {
                    within("a ping limit (ms)", ms, play::PING.0, play::PING.1)?;
                }
                Step::MaxPing { ms }
            }
            Step::TeamCount { teams } => {
                within("teams", teams, play::TEAM_COUNT.0, play::TEAM_COUNT.1)?;
                Step::TeamCount { teams }
            }
            Step::Weight { of, name, mode, weight } => {
                let of = of.trim().to_lowercase();
                if !play::WEIGHT_OF.contains(&of.as_str()) {
                    return Err(format!("a weight is on a map, a gametype or a game (a map in a mode), not `{of}`"));
                }
                let what = if of == "gametype" { "a game type" } else { "a map" };
                let name = play::name_of(what, &name)?;
                let mode = match (of.as_str(), mode) {
                    ("game", Some(mode)) => Some(play::name_of("a mode", &mode)?),
                    ("game", None) => return Err("a game's weight names its map and its mode (weight game Guardian Slayer 5)".to_owned()),
                    (_, _) => None,
                };
                if let Some(weight) = weight {
                    within("a weight", weight, 0, play::WEIGHT_MOST)?;
                }
                Step::Weight { of, name, mode, weight }
            }
            Step::SaveForge { name } => {
                let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
                if let Some(name) = &name {
                    play::save_name(name)?;
                }
                Step::SaveForge { name }
            }
            Step::Panel { id, title, lines, buttons, progress, slot, color, timeout } => {
                let parts = play::PanelParts::checked(lines, buttons, progress, slot, color, timeout)?;
                Step::Panel {
                    id: play::panel_id(&id)?,
                    title: play::panel_title(&title)?,
                    lines: parts.lines,
                    buttons: parts.buttons,
                    progress: parts.progress,
                    slot: parts.slot,
                    color: parts.color,
                    timeout: parts.timeout,
                }
            }
            Step::PanelUpdate { id, lines, buttons, progress, slot, color, timeout } => {
                let parts = play::PanelParts::checked(lines, buttons, progress, slot, color, timeout)?;
                if parts.is_empty() {
                    return Err("a panel's update changes something: its lines, buttons, progress, slot, colour or how long it shows".to_owned());
                }
                Step::PanelUpdate {
                    id: play::panel_id(&id)?,
                    lines: parts.lines,
                    buttons: parts.buttons,
                    progress: parts.progress,
                    slot: parts.slot,
                    color: parts.color,
                    timeout: parts.timeout,
                }
            }
            Step::PanelHide { id } => Step::PanelHide { id: play::panel_id(&id)? },
            other => other,
        })
    }
}

/// The longest a timed kick, mute or mark lasts: a year (a mark for good has no time at all).
pub const LONGEST: u32 = 365 * 86_400;

/// The steps' and the conditions' word for a rank given in a trigger, or none (any).
mod rank_word_or_none {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::rank::Rank;

    pub fn serialize<S: Serializer>(rank: &Option<Rank>, serializer: S) -> Result<S::Ok, S::Error> {
        match rank {
            Some(rank) => serializer.serialize_str(rank.word()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Rank>, D::Error> {
        match Option::<String>::deserialize(deserializer)? {
            None => Ok(None),
            Some(word) => Rank::parse(&word).map(Some).ok_or_else(|| serde::de::Error::custom(format!("`{word}` isn't a rank"))),
        }
    }
}

/// A rank kept as its word (`moderator`).
mod rank_word {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::rank::Rank;

    pub fn serialize<S: Serializer>(rank: &Rank, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(rank.word())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rank, D::Error> {
        let word = String::deserialize(deserializer)?;
        Rank::parse(&word).ok_or_else(|| serde::de::Error::custom(format!("`{word}` isn't a rank")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_block_is_kept_as_its_kind_and_fields() {
        let trigger: Trigger = serde_json::from_value(json!({"kind": "every", "minutes": 30})).unwrap();
        assert_eq!(trigger, Trigger::Every { minutes: 30 });
        assert_eq!(serde_json::to_value(Trigger::Join).unwrap(), json!({"kind": "join"}));
        let condition: Condition = serde_json::from_value(json!({"kind": "staff_on", "rank": "moderator", "on": false})).unwrap();
        assert_eq!(condition, Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: false });
        let step: Step = serde_json::from_value(json!({"kind": "say", "to": 3, "text": "hi"})).unwrap();
        assert_eq!(step, Step::Say { to: Where::Server(3), text: "hi".into(), color: None });
        assert_eq!(serde_json::to_value(Step::Say { to: Where::Every, text: "x".into(), color: None }).unwrap(), json!({"kind": "say", "to": "every", "text": "x"}));
        let days: Condition = serde_json::from_value(json!({"kind": "day", "days": ["sun", "fri", "fri"]})).unwrap();
        assert_eq!(days.checked().unwrap(), Condition::Day { days: vec![Day::Friday, Day::Sunday] });
        assert!(serde_json::from_value::<Trigger>(json!({"kind": "weapon_kill"})).is_err(), "not one Huragok has");
        assert!(serde_json::from_value::<Step>(json!({"kind": "say", "to": "nowhere", "text": "x"})).is_err());
        assert!(serde_json::from_value::<Condition>(json!({"kind": "player_rank", "rank": "general", "or_above": true})).is_err());
    }

    #[test]
    fn fields_out_of_range_are_refused_with_what_they_are() {
        assert!(Trigger::Every { minutes: 0 }.checked().unwrap_err().contains("minutes goes from 1 to 10080"));
        assert!(Trigger::Down { seconds: 5 }.checked().is_err());
        assert!(Trigger::FrameRateUnder { fps: 60 }.checked().is_err() && Trigger::FrameRateBack { fps: 60 }.checked().is_ok());
        assert!(Trigger::At { clock: "0 20 * *".into() }.checked().unwrap_err().contains("five fields"));
        assert_eq!(Trigger::At { clock: " 0  20 * * 5".into() }.checked().unwrap(), Trigger::At { clock: "0 20 * * 5".into() });
        assert!(Condition::Players { server: None, at_least: 9, at_most: 4 }.checked().unwrap_err().contains("can't both hold"));
        assert_eq!(Condition::Kd { kd: 2.456, kills: 5 }.checked().unwrap(), Condition::Kd { kd: 2.46, kills: 5 });
        assert!(Condition::Time { from: "24:00".into(), to: "01:00".into() }.checked().is_err());
        assert_eq!(Condition::Time { from: "9:05".into(), to: "23:59".into() }.checked().unwrap(), Condition::Time { from: "09:05".into(), to: "23:59".into() });
        assert!(Condition::TeamsUneven { gap: 0 }.checked().unwrap_err().contains("a gap between the teams goes from 1 to 127"));
        assert!(Condition::TeamsUneven { gap: 128 }.checked().is_err() && Condition::TeamsUneven { gap: 2 }.checked().is_ok());
        let uneven: Condition = serde_json::from_value(json!({"kind": "teams_uneven", "gap": 3})).unwrap();
        assert_eq!((uneven.kind(), uneven), ("teams_uneven", Condition::TeamsUneven { gap: 3 }));
        assert!(Step::Wait { seconds: 301 }.checked().is_err());
        assert!(Step::MovePlayer { team: "Teal".into() }.checked().is_err());
        assert_eq!(Step::MovePlayer { team: " Blue".into() }.checked().unwrap(), Step::MovePlayer { team: "blue".into() });
        assert!(Step::Post { channel: "general".into(), text: "x".into() }.checked().unwrap_err().contains("its id, up to 20 digits"));
        assert!(Step::Post { channel: String::new(), text: "x".into() }.checked().unwrap_err().contains("needs its Discord channel"));
        assert!(Step::SayInTurn { to: Where::Here, texts: vec![] }.checked().is_err());
        assert!(Step::Say { to: Where::Here, text: "{nope}".into(), color: None }.checked().is_err());
    }

    #[test]
    fn medals_are_the_games_names_in_any_case_and_order() {
        let medals = Trigger::Medal { medals: vec!["killjoy".into(), "Double Kill".into(), "double kill".into()] }.checked().unwrap();
        assert_eq!(medals, Trigger::Medal { medals: vec!["Double Kill".into(), "Killjoy".into()] });
        assert!(Trigger::Medal { medals: vec!["Betrayal".into()] }.checked().unwrap_err().contains("isn't a medal"));
        assert_eq!(Trigger::Vote { subject: Some(" Kick ".into()) }.checked().unwrap(), Trigger::Vote { subject: Some("kick".into()) });
        assert_eq!(Trigger::Vote { subject: Some("any".into()) }.checked().unwrap(), Trigger::Vote { subject: None });
    }

    #[test]
    fn moments_and_states_have_their_own_limits() {
        assert_eq!(Trigger::Join.default_limits(), (0, 120));
        assert_eq!(Trigger::Every { minutes: 5 }.default_limits(), (0, 120));
        assert_eq!(Trigger::Betrayal.default_limits(), (30, 60));
        assert_eq!(Trigger::Down { seconds: 60 }.default_limits(), (30, 60));
        assert!(Trigger::Vote { subject: None }.has_player() && !Trigger::Full.has_player());
    }
}
