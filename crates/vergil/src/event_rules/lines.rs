//! A rule written and read as lines (stage 6): what `huragok event-rules` takes (`--when`, `--if`, `--then`) and what
//! Discord's form shows and reads back, one line for WHEN, a line for each condition and each step. Each line starts
//! with its block's kind as kept (`every 30`, `players 1-128`, `say: Welcome!`); what follows is its fields. The
//! window edits the same blocks in forms. Writing a rule out and reading it back gives the same rule.
//!
//! | Block | Lines |
//! |---|---|
//! | WHEN | `join`, `leave`, `first_kill`, `betrayal`, `game_start`, `game_end`, `ballot`, `back`, `full`, `empty`, `medal` (any) or `medal Double Kill, Killjoy`, `kills_reached 25`, `frame_rate_under 30`, `frame_rate_back 55`, `vote` (any) or `vote kick`, `down 120`, `players_up_to 8`, `players_under 3`, `every 30`, `at 0 20 * * 5`; `chat gg, good game` (`chat team: …`), `first_join`, `back_after 30` (days), `new_name`, `on_for 60` (minutes), `death`, `suicide`, `team_changed`, `rank_given` (any) or `rank_given member`, `rank_taken`, `linked`, `cheat`, `server_started`, `server_restarted`, `update_waiting`, `counter kills_today player daily 50`; `vote_ended` (any end) or `vote_ended passed kick` (`failed`, `cancelled`), `refused`, `team_score 50`, `poll_answered` (any outcome) or `poll_answered Slayer`, `vote_gate` (any) or `vote_gate kick`; `bot_join` (any bot) or `bot_join DJ1`, `bot_leave` or `bot_leave DJ1`, `panel_press` (any), `panel_press news` (one panel) or `panel_press news Yes` (one button, by its label) |
//! | ONLY IF | `players 1-16` (`on Alpha`), `staff_on moderator any` (`here`, `others`), `staff_off …`, `player_rank member` (`member+`: or above), `kd 2.5 10`, `day sat sun`, `time 18:00-23:59`, `frame_rate_under 40`, `map guardian`, `mode slayer`, `server_is up Alpha`, `teams_uneven 2`; `not <any of these>`, `any_of` then a line `or <condition>` for each (`not any_of` too), `name_is John Halo` (`*halo*`), `name_has halo`, `player_id <ID>, <ID>`, `marked kick_voted player+target` (`here`), `first_time`, `visits 100-`, `known_for 30`, `linked`, `team red`, `alive`, `kills 10-`, `deaths -5`, `betrayals 3-`, `suicides 2-`, `muted`, `strikes 1-`, `counter kills_today player daily 10-`, `chance 25`, `date 12-24..12-26`, `phase lobby`, `team_size red 4-`, `target_rank member+`; `tag ABC`, `device <fingerprint>, …` (`device none`), `score red 40-`, `score_gap 10-`, `next_is guardian` |
//! | THEN | `say: …` (`say every: …`, `say others: …`, `say on Alpha: …`), `say_in_turn: … \|\| …`, `tell_player: …`, `tell_staff moderator any: …`, `cancel_vote`, `shuffle`, `move_player blue`, `wait 10`, `post #staff: …` (`post: …` keeps the channel picked); `kick: …`, `kick_for 10m: …`, `mute voice 10m: …` (`text`, `all`; no time: as long as the server keeps it), `say_random: … \|\| …`, `note: …`, `balance`, `voice global off 10m` (`team`, `proximity`, `all`; `on`), `count kills_today player daily +1` (`-1`, `= 0`), `mark kick_voted player+target 1h` (no time: for good; `here`), `unmark regulars player`; `say #33aaff: …` (a colour, after where), `poll 60: Next one? \|\| Slayer \|\| Oddball`, `dm: …`; `allow_vote`, `deny_vote: …`, `start_vote endround` (`endgame`, `shuffle`, `balance`, `kick`, `playlist`), `pass_vote`, `next_map Guardian Slayer` (`Last Resort \|\| Capture the Flag`, a map with a space and no mode `Last Resort \|\|`; `next_map clear`), `queue_add …`, `queue_clear`, `load Guardian Slayer`, `next`, `replay`, `end_round`, `end_game`, `forge gravity 50` (`noclip on`…), `server_name: …`, `max_ping 150` (`off`), `team_count 4`, `joins open` (`closed`), `weight map Guardian 10` (`gametype`, `game <map> <mode>`; `reset`), `save_state`, `save_forge [name]`, `restart_when_empty`, `restart_after_game`; `panel news side #33aaff 30s progress 40: Title \|\| line one \|\| line two \|\| buttons: Yes, No` (after the id, in any order and each left out for the server's own: `top`/`side`/`center`, `#RRGGBB` or `color off`, how long or `stays`, `progress 0-100`, `{count:<name>}` or `off`; after the colon, the title, up to 4 lines, and the buttons, labels only), `panel_update news progress {count:votes}` (the parts given; lines and buttons after a colon: `panel_update news: line one \|\| buttons: Yes, No`), `panel_hide news` |
//! | limits | `cooldown 30, per_hour 60, zone local` (`per_hour none`: no most), and for a rule that changes a live setting `restart reset` (what it changed goes back at the server's next start or restart) or `restart keep` |
//! | OTHERWISE | any THEN line after `otherwise:` (`otherwise: mark kick_voted player+target 1h`), in the THEN lines |
//!
//! A server is named by its name (`server 9` for one Huragok has no name for); a channel by `#name` or its id. Where a
//! rule runs is `every server`, its servers' names, or `nowhere` (no server: every one unticked, or its servers
//! removed).

use super::blocks::{CHANNELS, Condition, Day, Place, ServerState, Step, Trigger, Where};
use super::parts::{Change, Counter, Silence, Span, Voice, Whom, seconds_of, seconds_word};
use super::play::{Game, VoteEnd};
use super::read::Names;
use super::{EventRule, Scope};
use crate::rank::Rank;

/// What separates the messages of a `say_in_turn` on its line.
pub const TURN_SEPARATOR: &str = " || ";

/// A line's kind (its first word, in lower case, `-` read as `_`) and the rest, trimmed.
fn split(line: &str) -> (String, &str) {
    let line = line.trim();
    let end = line.find(|c: char| c.is_whitespace() || c == ':').unwrap_or(line.len());
    (line[..end].to_lowercase().replace('-', "_"), line[end..].trim_start())
}

fn number(what: &str, text: &str) -> Result<u32, String> {
    text.trim().parse().map_err(|_| format!("{what} is a whole number, not `{}`", text.trim()))
}

fn rank(text: &str) -> Result<Rank, String> {
    Rank::parse(text).ok_or_else(|| format!("`{}` isn't a rank: member, probationary, moderator, admin, faculty or host", text.trim()))
}

fn place_word(place: Place) -> &'static str {
    match place {
        Place::Any => "any",
        Place::Here => "here",
        Place::Others => "others",
    }
}

fn place(text: &str) -> Result<Place, String> {
    match text.trim().to_lowercase().as_str() {
        "" | "any" => Ok(Place::Any),
        "here" => Ok(Place::Here),
        "others" | "other" => Ok(Place::Others),
        other => Err(format!("where is any, here or others, not `{other}`")),
    }
}

/// A server by its name (any case), or `server 9`.
fn server(text: &str, names: &Names<'_>) -> Result<i64, String> {
    let text = text.trim();
    if let Some((id, _)) = names.servers.iter().find(|(_, name)| name.eq_ignore_ascii_case(text)) {
        return Ok(*id);
    }
    if let Some(id) = text.to_lowercase().strip_prefix("server ").and_then(|n| n.trim().parse::<i64>().ok()) {
        return Ok(id);
    }
    let known: Vec<&str> = names.servers.iter().map(|(_, name)| name.as_str()).collect();
    Err(format!("there's no server called `{text}` (there's {})", if known.is_empty() { "none".to_owned() } else { known.join(", ") }))
}

/// A server as a line names it.
fn server_name(id: i64, names: &Names<'_>) -> String {
    names.server(id)
}

/// A channel by `#name` or its id; empty stays empty (the channel picked elsewhere).
fn channel(text: &str, names: &Names<'_>) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(text.to_owned());
    }
    let wanted = text.trim_start_matches('#');
    match names.channels.iter().find(|(_, name)| name.eq_ignore_ascii_case(wanted)) {
        Some((id, _)) => Ok(id.clone()),
        None => Err(format!("the Discord bot can't post in a channel called #{wanted} (or it isn't online to say)")),
    }
}

/// A channel as a line names it.
fn channel_name(id: &str, names: &Names<'_>) -> String {
    names.channels.iter().find(|(c, _)| c == id).map_or_else(|| id.to_owned(), |(_, name)| format!("#{name}"))
}

// ---- WHEN --------------------------------------------------------------------------------------------------------

/// WHEN as a line: `every 30`.
pub fn trigger_line(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Medal { medals } if medals.is_empty() => "medal".to_owned(),
        Trigger::Medal { medals } => format!("medal {}", medals.join(", ")),
        Trigger::KillsReached { kills } => format!("kills_reached {kills}"),
        Trigger::FrameRateUnder { fps } => format!("frame_rate_under {fps}"),
        Trigger::FrameRateBack { fps } => format!("frame_rate_back {fps}"),
        Trigger::Vote { subject: None } => "vote".to_owned(),
        Trigger::Vote { subject: Some(word) } => format!("vote {word}"),
        Trigger::Down { seconds } => format!("down {seconds}"),
        Trigger::PlayersUpTo { players } => format!("players_up_to {players}"),
        Trigger::PlayersUnder { players } => format!("players_under {players}"),
        Trigger::Every { minutes } => format!("every {minutes}"),
        Trigger::At { clock } => format!("at {clock}"),
        // A word with a colon in it (`:)`) goes after `any:`, so no part of it is read as a channel or the colon after
        // `chat`
        Trigger::Chat { words, channel: None } if words.iter().any(|w| w.contains(':')) => format!("chat any: {}", words.join(", ")),
        Trigger::Chat { words, channel: None } => format!("chat {}", words.join(", ")),
        Trigger::Chat { words, channel: Some(channel) } => format!("chat {channel}: {}", words.join(", ")),
        Trigger::BackAfter { days } => format!("back_after {days}"),
        Trigger::OnFor { minutes } => format!("on_for {minutes}"),
        Trigger::RankGiven { rank: Some(rank) } => format!("rank_given {}", rank.word()),
        Trigger::Counter { counter, value } => format!("counter {} {value}", counter.word()),
        Trigger::VoteEnded { state, subject } => {
            let state = state.map(|s| format!(" {}", s.word())).unwrap_or_default();
            let subject = subject.as_ref().map(|s| format!(" {s}")).unwrap_or_default();
            format!("vote_ended{state}{subject}")
        }
        Trigger::TeamScore { score } => format!("team_score {score}"),
        Trigger::PollAnswered { answer: Some(answer) } => format!("poll_answered {answer}"),
        Trigger::VoteGate { subject: Some(word) } => format!("vote_gate {word}"),
        Trigger::BotJoin { name: Some(name) } => format!("bot_join {name}"),
        Trigger::BotLeave { name: Some(name) } => format!("bot_leave {name}"),
        Trigger::PanelPress { panel: Some(panel), button: None } => format!("panel_press {panel}"),
        Trigger::PanelPress { panel: Some(panel), button: Some(button) } => format!("panel_press {panel} {button}"),
        other => other.kind().to_owned(),
    }
}

/// The triggers' kinds, as a line starts.
pub const TRIGGERS: [&str; 44] = [
    "join", "leave", "medal", "first_kill", "kills_reached", "betrayal", "vote", "game_start", "game_end", "ballot", "frame_rate_under", "frame_rate_back", "down", "back", "full",
    "empty", "players_up_to", "players_under", "every", "at", "chat", "first_join", "back_after", "new_name", "on_for", "death", "suicide", "team_changed", "rank_given",
    "rank_taken", "linked", "cheat", "server_started", "server_restarted", "update_waiting", "counter", "vote_ended", "refused", "team_score", "poll_answered", "vote_gate",
    "bot_join", "bot_leave", "panel_press",
];

/// WHEN read from a line, checked.
pub fn trigger(line: &str) -> Result<Trigger, String> {
    let (kind, rest) = split(line);
    let nothing_more = |t: Trigger| if rest.is_empty() { Ok(t) } else { Err(format!("`{kind}` takes nothing after it")) };
    let trigger = match kind.as_str() {
        "join" => nothing_more(Trigger::Join)?,
        "leave" => nothing_more(Trigger::Leave)?,
        "first_kill" => nothing_more(Trigger::FirstKill)?,
        "betrayal" => nothing_more(Trigger::Betrayal)?,
        "game_start" => nothing_more(Trigger::GameStart)?,
        "game_end" => nothing_more(Trigger::GameEnd)?,
        "ballot" => nothing_more(Trigger::Ballot)?,
        "back" => nothing_more(Trigger::Back)?,
        "full" => nothing_more(Trigger::Full)?,
        "empty" => nothing_more(Trigger::Empty)?,
        "medal" => {
            let medals: Vec<String> = rest.split(',').map(str::trim).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("any")).map(str::to_owned).collect();
            Trigger::Medal { medals }
        }
        "kills_reached" => Trigger::KillsReached { kills: number("kills", rest)? },
        "frame_rate_under" => Trigger::FrameRateUnder { fps: number("a frame rate", rest)? },
        "frame_rate_back" => Trigger::FrameRateBack { fps: number("a frame rate", rest)? },
        "vote" => Trigger::Vote { subject: (!rest.is_empty()).then(|| rest.to_owned()) },
        "down" => Trigger::Down { seconds: number("seconds down", rest)? },
        "players_up_to" => Trigger::PlayersUpTo { players: number("players", rest)? },
        "players_under" => Trigger::PlayersUnder { players: number("players", rest)? },
        "every" => Trigger::Every { minutes: number("minutes", rest)? },
        "at" => Trigger::At { clock: rest.to_owned() },
        "first_join" => nothing_more(Trigger::FirstJoin)?,
        "new_name" => nothing_more(Trigger::NewName)?,
        "death" => nothing_more(Trigger::Death)?,
        "suicide" => nothing_more(Trigger::Suicide)?,
        "team_changed" => nothing_more(Trigger::TeamChanged)?,
        "rank_taken" => nothing_more(Trigger::RankTaken)?,
        "linked" => nothing_more(Trigger::Linked)?,
        "cheat" => nothing_more(Trigger::Cheat)?,
        "server_started" => nothing_more(Trigger::ServerStarted)?,
        "server_restarted" => nothing_more(Trigger::ServerRestarted)?,
        "update_waiting" => nothing_more(Trigger::UpdateWaiting)?,
        "chat" => {
            // `chat team: gg, wp`: a channel before a colon; else every word is a word
            let rest = rest.trim_start_matches(':').trim();
            let (channel, words) = match rest.split_once(':') {
                Some((head, words)) if CHANNELS.contains(&head.trim().to_lowercase().as_str()) || head.trim().eq_ignore_ascii_case("any") => (Some(head.trim().to_owned()), words),
                _ => (None, rest),
            };
            Trigger::Chat { words: words.split(',').map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect(), channel }
        }
        "back_after" => Trigger::BackAfter { days: number("days away", rest.trim_end_matches('d'))? },
        "on_for" => Trigger::OnFor { minutes: number("minutes on", rest.trim_end_matches('m'))? },
        "rank_given" if rest.is_empty() || rest.eq_ignore_ascii_case("any") => Trigger::RankGiven { rank: None },
        "rank_given" => Trigger::RankGiven { rank: Some(rank(rest)?) },
        "counter" => {
            let (counter, rest) = Counter::parse(rest)?;
            let value = rest.trim().parse().map_err(|_| format!("a counter trigger is the counter, then the number it reaches (counter kills_today player 50), not `{}`", rest.trim()))?;
            Trigger::Counter { counter, value }
        }
        "vote_ended" => {
            let (mut state, mut subject) = (None, None);
            for word in rest.split_whitespace() {
                if let Some(end) = VoteEnd::parse(word) {
                    state = Some(end);
                } else if word.eq_ignore_ascii_case("any") {
                    continue;
                } else if subject.replace(word.to_owned()).is_some() {
                    return Err(format!("vote_ended is how it ended (passed, failed or cancelled), then the vote's subject (kick), not `{rest}`"));
                }
            }
            Trigger::VoteEnded { state, subject }
        }
        "refused" => nothing_more(Trigger::Refused)?,
        "team_score" => Trigger::TeamScore { score: number("a team's score", rest)? },
        "poll_answered" => Trigger::PollAnswered { answer: (!rest.is_empty()).then(|| rest.to_owned()) },
        "vote_gate" => Trigger::VoteGate { subject: (!rest.is_empty()).then(|| rest.to_owned()) },
        "bot_join" => Trigger::BotJoin { name: (!rest.is_empty()).then(|| rest.to_owned()) },
        "bot_leave" => Trigger::BotLeave { name: (!rest.is_empty()).then(|| rest.to_owned()) },
        // `panel_press news Yes please`: the panel's id, then the button's label (spaces and all)
        "panel_press" => {
            let (panel, button) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(p, b)| (p, b.trim()));
            Trigger::PanelPress { panel: (!panel.is_empty()).then(|| panel.to_owned()), button: (!button.is_empty()).then(|| button.to_owned()) }
        }
        "" => return Err("WHEN is empty: it's one of ".to_owned() + &TRIGGERS.join(", ")),
        other => return Err(format!("`{other}` isn't a WHEN Huragok has: it's one of {}", TRIGGERS.join(", "))),
    };
    trigger.checked()
}

// ---- ONLY IF -----------------------------------------------------------------------------------------------------

fn day_word(day: Day) -> &'static str {
    match day {
        Day::Monday => "mon",
        Day::Tuesday => "tue",
        Day::Wednesday => "wed",
        Day::Thursday => "thu",
        Day::Friday => "fri",
        Day::Saturday => "sat",
        Day::Sunday => "sun",
    }
}

fn day(text: &str) -> Result<Day, String> {
    let word = text.trim().to_lowercase();
    let short = word.get(..3).unwrap_or(&word);
    Ok(match short {
        "mon" => Day::Monday,
        "tue" => Day::Tuesday,
        "wed" => Day::Wednesday,
        "thu" => Day::Thursday,
        "fri" => Day::Friday,
        "sat" => Day::Saturday,
        "sun" => Day::Sunday,
        _ => return Err(format!("`{}` isn't a day: mon, tue, wed, thu, fri, sat or sun", text.trim())),
    })
}

fn state_word(state: ServerState) -> &'static str {
    match state {
        ServerState::Up => "up",
        ServerState::Down => "down",
        ServerState::Full => "full",
        ServerState::Empty => "empty",
    }
}

/// A condition as a line: `staff_on moderator any`.
pub fn condition_line(condition: &Condition, names: &Names<'_>) -> String {
    match condition {
        Condition::Players { server, at_least, at_most } => {
            let on = server.map(|id| format!(" on {}", server_name(id, names))).unwrap_or_default();
            format!("players {at_least}-{at_most}{on}")
        }
        Condition::StaffOn { rank, place, on } => format!("{} {} {}", if *on { "staff_on" } else { "staff_off" }, rank.word(), place_word(*place)),
        Condition::PlayerRank { rank, or_above } => format!("player_rank {}{}", rank.word(), if *or_above { "+" } else { "" }),
        Condition::Kd { kd, kills } => format!("kd {kd} {kills}"),
        Condition::Day { days } => format!("day {}", days.iter().map(|d| day_word(*d)).collect::<Vec<_>>().join(" ")),
        Condition::Time { from, to } => format!("time {from}-{to}"),
        Condition::FrameRateUnder { fps } => format!("frame_rate_under {fps}"),
        Condition::Map { words } => format!("map {words}").trim_end().to_owned(),
        Condition::Mode { words } => format!("mode {words}").trim_end().to_owned(),
        Condition::ServerIs { server, state } => format!("server_is {} {}", state_word(*state), server_name(*server, names)),
        Condition::TeamsUneven { gap } => format!("teams_uneven {gap}"),
        Condition::Not { condition } => format!("not {}", condition_line(condition, names)),
        Condition::AnyOf { conditions } => {
            let mut out = "any_of".to_owned();
            for condition in conditions {
                out.push_str("\nor ");
                out.push_str(&condition_line(condition, names));
            }
            out
        }
        Condition::NameIs { name } => format!("name_is {name}"),
        Condition::NameHas { words } => format!("name_has {words}"),
        Condition::PlayerId { ids } => format!("player_id {}", ids.join(", ")),
        Condition::Marked { mark, whom, here } => format!("marked {mark} {}{}", whom.word(), if *here { " here" } else { "" }),
        Condition::Visits { span } => format!("visits {}", span.word()),
        Condition::KnownFor { days } => format!("known_for {days}"),
        Condition::Team { team } => format!("team {team}"),
        Condition::Kills { span } => format!("kills {}", span.word()),
        Condition::Deaths { span } => format!("deaths {}", span.word()),
        Condition::Betrayals { span } => format!("betrayals {}", span.word()),
        Condition::Suicides { span } => format!("suicides {}", span.word()),
        Condition::Strikes { span } => format!("strikes {}", span.word()),
        Condition::Counter { counter, span } => format!("counter {} {}", counter.word(), span.word()),
        Condition::Chance { percent } => format!("chance {percent}"),
        Condition::Date { from, to } => format!("date {from}..{to}"),
        Condition::Phase { phase } => format!("phase {phase}"),
        Condition::TeamSize { team, span } => format!("team_size {team} {}", span.word()),
        Condition::TargetRank { rank, or_above } => format!("target_rank {}{}", rank.word(), if *or_above { "+" } else { "" }),
        Condition::Tag { tag } => format!("tag {tag}"),
        Condition::Device { devices } => format!("device {}", devices.join(", ")),
        Condition::Score { team, span } => format!("score {team} {}", span.word()),
        Condition::ScoreGap { span } => format!("score_gap {}", span.word()),
        Condition::NextIs { words } => format!("next_is {words}"),
        Condition::FirstTime | Condition::Linked | Condition::Alive | Condition::Muted => condition.kind().to_owned(),
    }
}

/// The conditions' kinds, as a line starts.
pub const CONDITIONS: [&str; 41] = [
    "players", "staff_on", "staff_off", "player_rank", "kd", "day", "time", "frame_rate_under", "map", "mode", "server_is", "teams_uneven", "not", "any_of", "name_is",
    "name_has", "player_id", "marked", "first_time", "visits", "known_for", "linked", "team", "alive", "kills", "deaths", "betrayals", "suicides", "muted", "strikes",
    "counter", "chance", "date", "phase", "team_size", "target_rank", "tag", "device", "score", "score_gap", "next_is",
];

/// A condition read from a line, checked.
pub fn condition(line: &str, names: &Names<'_>) -> Result<Condition, String> {
    let (kind, rest) = split(line);
    let condition = match kind.as_str() {
        "players" => {
            // ASCII lower case only: it keeps every byte where it was, so the place found is the line's own (a full
            // lower case makes some letters longer or shorter, `İ` or the Kelvin sign, and the slice would split one)
            let (range, on) = match rest.to_ascii_lowercase().find(" on ") {
                Some(at) => (&rest[..at], Some(server(&rest[at + 4..], names)?)),
                None => (rest, None),
            };
            let (low, high) = range.split_once('-').ok_or_else(|| format!("players is a range, as 1-16, not `{}`", range.trim()))?;
            Condition::Players { server: on, at_least: number("at least", low)?, at_most: number("at most", high)? }
        }
        "staff_on" | "staff_off" => {
            let mut words = rest.split_whitespace();
            let rank = rank(words.next().unwrap_or("moderator"))?;
            let place = place(&words.collect::<Vec<_>>().join(" "))?;
            Condition::StaffOn { rank, place, on: kind == "staff_on" }
        }
        "player_rank" => {
            let or_above = rest.trim_end().ends_with('+');
            Condition::PlayerRank { rank: rank(rest.trim_end().trim_end_matches('+'))?, or_above }
        }
        "kd" => {
            let mut words = rest.split_whitespace();
            let kd: f64 = words.next().unwrap_or("").parse().map_err(|_| format!("kd is kills for each death then kills, as kd 2.5 10, not `{rest}`"))?;
            let kills = number("kills", words.next().unwrap_or("0"))?;
            Condition::Kd { kd, kills }
        }
        "day" => Condition::Day { days: rest.split([' ', ',']).filter(|w| !w.trim().is_empty()).map(day).collect::<Result<_, _>>()? },
        "time" => {
            let (from, to) = rest.split_once('-').ok_or_else(|| format!("time is a range, as 18:00-23:59, not `{rest}`"))?;
            Condition::Time { from: from.trim().to_owned(), to: to.trim().to_owned() }
        }
        "frame_rate_under" => Condition::FrameRateUnder { fps: number("a frame rate", rest)? },
        "map" => Condition::Map { words: rest.to_owned() },
        "mode" => Condition::Mode { words: rest.to_owned() },
        "server_is" => {
            let (state, name) = rest.split_once(char::is_whitespace).ok_or_else(|| format!("server_is is a state then a server, as server_is up Alpha, not `{rest}`"))?;
            let state = match state.to_lowercase().as_str() {
                "up" => ServerState::Up,
                "down" => ServerState::Down,
                "full" => ServerState::Full,
                "empty" => ServerState::Empty,
                other => return Err(format!("a server is up, down, full or empty, not `{other}`")),
            };
            Condition::ServerIs { server: server(name, names)?, state }
        }
        "teams_uneven" => Condition::TeamsUneven { gap: number("a gap between the teams", rest)? },
        "not" => {
            if rest.is_empty() {
                return Err("`not` is followed by the condition it turns round: not player_id <ID>".to_owned());
            }
            Condition::Not { condition: Box::new(condition(rest, names)?) }
        }
        "any_of" => {
            // On one line, its alternatives after it joined by ` || `; in lines, each on an `or` line below it
            let alternatives: Vec<&str> = rest.split("||").map(str::trim).filter(|a| !a.is_empty()).collect();
            Condition::AnyOf { conditions: alternatives.iter().map(|a| condition(a, names)).collect::<Result<_, _>>()? }
        }
        "name_is" => Condition::NameIs { name: rest.to_owned() },
        "name_has" => Condition::NameHas { words: rest.to_owned() },
        "player_id" => Condition::PlayerId { ids: rest.split([',', ' ']).filter(|id| !id.trim().is_empty()).map(|id| id.trim().to_owned()).collect() },
        "marked" => {
            let (mark, whom, time, here) = mark_words(rest)?;
            if time.is_some() {
                return Err("`marked` takes no time: marked <name> <whom> [here]".to_owned());
            }
            Condition::Marked { mark, whom, here }
        }
        "first_time" | "linked" | "alive" | "muted" if !rest.is_empty() => return Err(format!("`{kind}` takes nothing after it")),
        "first_time" => Condition::FirstTime,
        "linked" => Condition::Linked,
        "alive" => Condition::Alive,
        "muted" => Condition::Muted,
        "visits" => Condition::Visits { span: Span::parse("visits", rest)? },
        "known_for" => Condition::KnownFor { days: number("days known", rest.trim_end_matches('d'))? },
        "team" => Condition::Team { team: rest.to_owned() },
        "kills" => Condition::Kills { span: Span::parse("kills", rest)? },
        "deaths" => Condition::Deaths { span: Span::parse("deaths", rest)? },
        "betrayals" => Condition::Betrayals { span: Span::parse("betrayals", rest)? },
        "suicides" => Condition::Suicides { span: Span::parse("suicides", rest)? },
        "strikes" => Condition::Strikes { span: Span::parse("strikes", rest)? },
        "counter" => {
            let (counter, rest) = Counter::parse(rest)?;
            Condition::Counter { counter, span: Span::parse("a counter's range", rest)? }
        }
        "chance" => Condition::Chance { percent: number("a chance", rest.trim_end_matches('%'))? },
        "date" => {
            let (from, to) = rest.split_once("..").ok_or_else(|| format!("a date is a range of days, as date 12-24..12-26, not `{rest}`"))?;
            Condition::Date { from: from.trim().to_owned(), to: to.trim().to_owned() }
        }
        "phase" => Condition::Phase { phase: rest.to_owned() },
        "team_size" => {
            let (team, span) = rest.split_once(char::is_whitespace).ok_or_else(|| format!("team_size is a team then a number or range, as team_size red 4-, not `{rest}`"))?;
            Condition::TeamSize { team: team.to_owned(), span: Span::parse("a team's size", span)? }
        }
        "target_rank" => {
            let or_above = rest.trim_end().ends_with('+');
            Condition::TargetRank { rank: rank(rest.trim_end().trim_end_matches('+'))?, or_above }
        }
        "tag" => Condition::Tag { tag: rest.to_owned() },
        "device" => Condition::Device { devices: rest.split(',').map(str::trim).filter(|d| !d.is_empty()).map(str::to_owned).collect() },
        "score" => {
            let (team, span) = rest.split_once(char::is_whitespace).ok_or_else(|| format!("score is a team then a number or range, as score red 40-, not `{rest}`"))?;
            Condition::Score { team: team.to_owned(), span: Span::parse("a team's score", span)? }
        }
        "score_gap" => Condition::ScoreGap { span: Span::parse("a lead", rest)? },
        "next_is" => Condition::NextIs { words: rest.to_owned() },
        other => return Err(format!("`{other}` isn't an ONLY IF Huragok has: it's one of {}", CONDITIONS.join(", "))),
    };
    condition.checked()
}

// ---- THEN --------------------------------------------------------------------------------------------------------

fn where_line(to: Where, names: &Names<'_>) -> String {
    match to {
        Where::Here => String::new(),
        Where::Every => " every".to_owned(),
        Where::Others => " others".to_owned(),
        Where::Server(id) => format!(" on {}", server_name(id, names)),
    }
}

fn where_of(text: &str, names: &Names<'_>) -> Result<Where, String> {
    let text = text.trim();
    match text.to_lowercase().as_str() {
        "" | "here" => Ok(Where::Here),
        "every" | "all" => Ok(Where::Every),
        "others" => Ok(Where::Others),
        lower => match lower.strip_prefix("on ") {
            Some(_) => Ok(Where::Server(server(&text[3..], names)?)),
            None => Ok(Where::Server(server(text, names)?)),
        },
    }
}

/// A step as a line: `say every: Welcome!`.
pub fn step_line(step: &Step, names: &Names<'_>) -> String {
    match step {
        Step::Say { to, text, color } => {
            let color = color.as_ref().map(|c| format!(" {c}")).unwrap_or_default();
            format!("say{}{color}: {text}", where_line(*to, names))
        }
        Step::SayInTurn { to, texts } => format!("say_in_turn{}: {}", where_line(*to, names), texts.join(TURN_SEPARATOR)),
        Step::TellPlayer { text } => format!("tell_player: {text}"),
        Step::TellStaff { rank, place, text } => format!("tell_staff {} {}: {text}", rank.word(), place_word(*place)),
        Step::MovePlayer { team } => format!("move_player {team}"),
        Step::Wait { seconds } => format!("wait {seconds}"),
        Step::Post { channel, text } if channel.is_empty() => format!("post: {text}"),
        Step::Post { channel, text } => format!("post {}: {text}", channel_name(channel, names)),
        Step::Kick { reason } => format!("kick: {reason}"),
        Step::KickFor { seconds, reason } => format!("kick_for {}: {reason}", seconds_word(*seconds)),
        Step::Mute { silence, seconds, reason } => {
            let time = seconds.map(|s| format!(" {}", seconds_word(s))).unwrap_or_default();
            format!("mute {}{time}: {reason}", silence.word())
        }
        Step::SayRandom { to, texts } => format!("say_random{}: {}", where_line(*to, names), texts.join(TURN_SEPARATOR)),
        Step::Note { text } => format!("note: {text}"),
        Step::Voice { voice, on, minutes } => {
            let time = minutes.map(|m| format!(" {}", seconds_word(m * 60))).unwrap_or_default();
            format!("voice {} {}{time}", voice.word(), if *on { "on" } else { "off" })
        }
        Step::Count { counter, change } => format!("count {} {}", counter.word(), change.word()),
        Step::Mark { mark, whom, seconds, here } => {
            let time = seconds.map(|s| format!(" {}", seconds_word(s))).unwrap_or_default();
            format!("mark {mark} {}{time}{}", whom.word(), if *here { " here" } else { "" })
        }
        Step::Unmark { mark, whom, here } => format!("unmark {mark} {}{}", whom.word(), if *here { " here" } else { "" }),
        Step::Poll { seconds, question, answers } => format!("poll {seconds}: {question}{TURN_SEPARATOR}{}", answers.join(TURN_SEPARATOR)),
        Step::Dm { text } => format!("dm: {text}"),
        Step::DenyVote { reason } => format!("deny_vote: {reason}"),
        Step::StartVote { vote } => format!("start_vote {vote}"),
        Step::NextMap { game: Some(game) } => format!("next_map {}", game.word()),
        Step::NextMap { game: None } => "next_map clear".to_owned(),
        Step::QueueAdd { game } => format!("queue_add {}", game.word()),
        Step::Load { game } => format!("load {}", game.word()),
        Step::Forge { switch, value } => format!("forge {switch} {value}"),
        Step::ServerName { text } => format!("server_name: {text}"),
        Step::MaxPing { ms: Some(ms) } => format!("max_ping {ms}"),
        Step::MaxPing { ms: None } => "max_ping off".to_owned(),
        Step::TeamCount { teams } => format!("team_count {teams}"),
        Step::Joins { open } => format!("joins {}", if *open { "open" } else { "closed" }),
        Step::Weight { of, name, mode, weight } => {
            let target = match mode {
                Some(mode) => Game { map: name.clone(), mode: Some(mode.clone()) }.word(),
                None => name.clone(),
            };
            format!("weight {of} {target} {}", weight.map_or_else(|| "reset".to_owned(), |w| w.to_string()))
        }
        Step::SaveForge { name: Some(name) } => format!("save_forge {name}"),
        Step::Panel { id, title, lines, buttons, progress, slot, color, timeout } => {
            let head = panel_head(id, slot.as_deref(), color.as_deref(), *timeout, progress.as_deref());
            format!("panel {head}: {}", panel_body(Some(title), lines, buttons))
        }
        Step::PanelUpdate { id, lines, buttons, progress, slot, color, timeout } => {
            let head = panel_head(id, slot.as_deref(), color.as_deref(), *timeout, progress.as_deref());
            if lines.is_empty() && buttons.is_empty() { format!("panel_update {head}") } else { format!("panel_update {head}: {}", panel_body(None, lines, buttons)) }
        }
        Step::PanelHide { id } => format!("panel_hide {id}"),
        other => other.kind().to_owned(),
    }
}

/// What starts the buttons' part of a panel's line: `… || buttons: Yes, No`.
pub const BUTTONS: &str = "buttons:";

/// A panel's head as a line writes it: its id, then each part it gives (where, its colour, how long, its progress).
fn panel_head(id: &str, slot: Option<&str>, color: Option<&str>, timeout: Option<u32>, progress: Option<&str>) -> String {
    let mut head = id.to_owned();
    if let Some(slot) = slot {
        head.push_str(&format!(" {slot}"));
    }
    match color {
        Some("off") => head.push_str(" color off"),
        Some(color) => head.push_str(&format!(" {color}")),
        None => {}
    }
    match timeout {
        Some(0) => head.push_str(" stays"),
        Some(seconds) => head.push_str(&format!(" {}", seconds_word(seconds))),
        None => {}
    }
    if let Some(progress) = progress {
        head.push_str(&format!(" progress {progress}"));
    }
    head
}

/// A panel's words as a line writes them after its colon: its title (a `panel`'s), its lines, then its buttons, `||`
/// between each.
fn panel_body(title: Option<&String>, lines: &[String], buttons: &[String]) -> String {
    let mut parts: Vec<String> = title.into_iter().chain(lines).cloned().collect();
    if !buttons.is_empty() {
        parts.push(format!("{BUTTONS} {}", buttons.join(", ")));
    }
    parts.join(TURN_SEPARATOR)
}

/// A panel's parts as they come before its colon, read: (slot, colour, how long, progress). The id is read before.
#[allow(clippy::type_complexity)] // a panel's four optional parts
fn panel_head_parts(words: &[&str]) -> Result<(Option<String>, Option<String>, Option<u32>, Option<String>), String> {
    let (mut slot, mut color, mut timeout, mut progress) = (None, None, None, None);
    let mut at = 0;
    while at < words.len() {
        let word = words[at];
        let lower = word.to_lowercase();
        let next = || words.get(at + 1).copied().ok_or_else(|| format!("`{word}` is followed by its value: {word} <value>"));
        match lower.as_str() {
            "top" | "side" | "center" | "centre" => slot = Some(lower.clone()),
            "color" | "colour" => {
                color = Some(next()?.to_owned());
                at += 1;
            }
            "progress" => {
                progress = Some(next()?.to_owned());
                at += 1;
            }
            "stays" | "0" => timeout = Some(0),
            _ if word.starts_with('#') => color = Some(word.to_owned()),
            _ => {
                timeout = Some(seconds_of("how long a panel shows", word).map_err(|_| {
                    format!("after a panel's id come top, side or center, a #RRGGBB colour (or color off), how long it shows (30s, 5m, or stays) and progress <0-100|{{count:<name>}}|off>, not `{word}`")
                })?);
            }
        }
        at += 1;
    }
    Ok((slot, color, timeout, progress))
}

/// A panel's words after its colon, read: its title (for a `panel`), its lines, and its buttons (`buttons: Yes, No`).
fn panel_text(text: &str, titled: bool) -> Result<(String, Vec<String>, Vec<String>), String> {
    let mut texts: Vec<String> = Vec::new();
    let mut buttons: Option<Vec<String>> = None;
    for part in text.split("||").map(str::trim) {
        if part.get(..BUTTONS.len()).is_some_and(|head| head.eq_ignore_ascii_case(BUTTONS)) {
            if buttons.is_some() {
                return Err(format!("a panel names its buttons once: `{BUTTONS} Yes, No`"));
            }
            buttons = Some(part[BUTTONS.len()..].split(',').map(str::trim).filter(|b| !b.is_empty()).map(str::to_owned).collect());
        } else {
            texts.push(part.to_owned());
        }
    }
    // An update with buttons alone has no lines: nothing before its `buttons:`
    if texts.len() == 1 && texts[0].is_empty() && (!titled || buttons.is_some()) {
        texts.clear();
    }
    let title = if titled {
        if texts.is_empty() || texts[0].is_empty() {
            return Err("a panel's title comes after its colon: panel news: Tonight's game || a line || buttons: Yes, No".to_owned());
        }
        texts.remove(0)
    } else {
        String::new()
    };
    Ok((title, texts, buttons.unwrap_or_default()))
}

/// Where a line's head ends and its text starts: its first colon, or for a panel's its first outside a placeholder's
/// braces (`progress {count:votes}: …`).
fn colon_of(kind: &str, rest: &str) -> Option<usize> {
    if !matches!(kind, "panel" | "panel_update") {
        return rest.find(':');
    }
    let mut depth = 0usize;
    for (at, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => return Some(at),
            _ => {}
        }
    }
    None
}

/// What starts an OTHERWISE step's line among the THEN lines.
pub const OTHERWISE: &str = "otherwise:";

/// An OTHERWISE step as a line: `otherwise: mark kick_voted player+target 1h`.
pub fn otherwise_line(step: &Step, names: &Names<'_>) -> String {
    format!("{OTHERWISE} {}", step_line(step, names))
}

/// A mark's words: its name, whom, then a time or `here` in any order. The time, if one is given (`Some(None)`: none
/// given but asked; `None`: not given), and whether `here` is, after whom (a mark may be named `here`).
#[allow(clippy::type_complexity)] // a mark's four parts
fn mark_words(text: &str) -> Result<(String, Whom, Option<Option<u32>>, bool), String> {
    let mut words = text.split_whitespace();
    let mark = words.next().ok_or_else(|| "a mark is named, then whom it's on: mark kick_voted player+target 1h".to_owned())?;
    let whom = Whom::parse(words.next().ok_or_else(|| format!("a mark is named, then whom it's on (player, target, killer, victim, or two joined by +): `{text}`"))?)?;
    let (mut time, mut here) = (None, false);
    for word in words {
        if word.eq_ignore_ascii_case("here") {
            here = true;
            continue;
        }
        if time.is_some() {
            return Err(format!("a mark takes one time at most: `{text}`"));
        }
        time = Some(Some(seconds_of("a mark's time", word)?));
    }
    Ok((mark.to_owned(), whom, time, here))
}

/// The steps' kinds, as a line starts.
pub const STEPS: [&str; 46] = [
    "say", "say_in_turn", "tell_player", "tell_staff", "cancel_vote", "shuffle", "move_player", "wait", "post", "kick", "kick_for", "mute", "say_random", "note", "balance",
    "voice", "count", "mark", "unmark", "poll", "dm", "allow_vote", "deny_vote", "start_vote", "pass_vote", "next_map", "queue_add", "queue_clear", "load", "next", "replay",
    "end_round", "end_game", "forge", "server_name", "max_ping", "team_count", "joins", "weight", "save_state", "save_forge", "restart_when_empty", "restart_after_game",
    "panel", "panel_update", "panel_hide",
];

/// The steps whose line is its fields alone, never a colon and a text after them (a map's name may hold a colon:
/// `workshop:<item>/<map>`).
const WHOLE: [&str; 6] = ["next_map", "queue_add", "load", "weight", "forge", "save_forge"];

/// A step read from a line, checked (a `post:` with no channel is kept with none, for the editor to fill).
pub fn step(line: &str, names: &Names<'_>) -> Result<Step, String> {
    let (kind, rest) = split(line);
    // What comes before the line's text, and its text
    let (head, text) = match colon_of(&kind, rest) {
        Some(at) if !WHOLE.contains(&kind.as_str()) => (rest[..at].trim(), Some(rest[at + 1..].trim())),
        _ => (rest.trim(), None),
    };
    let text_of = || text.map(str::to_owned).ok_or_else(|| format!("`{kind}` says something: write it after a colon, as `{kind}: hello`"));
    let step = match kind.as_str() {
        "say" => {
            let text = text_of()?;
            // A colour last, after where: `say every #33aaff: …`
            let (place, color) = match head.rsplit_once(char::is_whitespace).map_or((None, head), |(a, b)| (Some(a), b)) {
                (place, word) if word.starts_with('#') => (place.unwrap_or(""), Some(word.to_owned())),
                _ => (head, None),
            };
            Step::Say { to: where_of(place, names)?, text, color }
        }
        "say_in_turn" => {
            let texts = text_of()?.split("||").map(|t| t.trim().to_owned()).collect();
            Step::SayInTurn { to: where_of(head, names)?, texts }
        }
        "tell_player" => Step::TellPlayer { text: text_of()? },
        "tell_staff" => {
            text_of()?;
            let mut words = head.split_whitespace();
            let rank = rank(words.next().unwrap_or("moderator"))?;
            let place = place(&words.collect::<Vec<_>>().join(" "))?;
            Step::TellStaff { rank, place, text: text_of()? }
        }
        "cancel_vote" if rest.is_empty() => Step::CancelVote,
        "shuffle" if rest.is_empty() => Step::Shuffle,
        "balance" if rest.is_empty() => Step::Balance,
        "allow_vote" if rest.is_empty() => Step::AllowVote,
        "pass_vote" if rest.is_empty() => Step::PassVote,
        "queue_clear" if rest.is_empty() => Step::QueueClear,
        "next" if rest.is_empty() => Step::Next,
        "replay" if rest.is_empty() => Step::Replay,
        "end_round" if rest.is_empty() => Step::EndRound,
        "end_game" if rest.is_empty() => Step::EndGame,
        "save_state" if rest.is_empty() => Step::SaveState,
        "restart_when_empty" if rest.is_empty() => Step::RestartWhenEmpty,
        "restart_after_game" if rest.is_empty() => Step::RestartAfterGame,
        "cancel_vote" | "shuffle" | "balance" | "allow_vote" | "pass_vote" | "queue_clear" | "next" | "replay" | "end_round" | "end_game" | "save_state" | "restart_when_empty"
        | "restart_after_game" => return Err(format!("`{kind}` takes nothing after it")),
        "poll" => {
            let seconds = number("a poll's seconds", head.trim_end_matches('s'))?;
            let mut parts = text_of().map_err(|_| "a poll is its seconds, then its question and answers: poll 60: Next one? || Slayer || Oddball".to_owned())?.split("||").map(|t| t.trim().to_owned()).collect::<Vec<_>>();
            if parts.len() < 2 {
                return Err("a poll's question and answers go after its colon, || between each: poll 60: Next one? || Slayer || Oddball".to_owned());
            }
            let question = parts.remove(0);
            Step::Poll { seconds, question, answers: parts }
        }
        "dm" => Step::Dm { text: text_of()? },
        "deny_vote" => Step::DenyVote { reason: text_of().map_err(|_| "a denied call says why, as its caller reads it: deny_vote: <reason>".to_owned())? },
        "start_vote" => Step::StartVote { vote: head.to_owned() },
        "next_map" if head.eq_ignore_ascii_case("clear") => Step::NextMap { game: None },
        "next_map" => Step::NextMap { game: Some(Game::parse(head, false)?) },
        "queue_add" => Step::QueueAdd { game: Game::parse(head, false)? },
        "load" => Step::Load { game: Game::parse(head, true)? },
        "forge" => {
            let (switch, value) = head.split_once(char::is_whitespace).ok_or_else(|| format!("forge is a switch then its value, as forge gravity 50 or forge noclip on, not `{head}`"))?;
            Step::Forge { switch: switch.to_owned(), value: value.to_owned() }
        }
        "server_name" => Step::ServerName { text: text_of()? },
        "max_ping" if head.eq_ignore_ascii_case("off") => Step::MaxPing { ms: None },
        "max_ping" => Step::MaxPing { ms: Some(number("a ping limit (ms)", head.trim_end_matches("ms"))?) },
        "team_count" => Step::TeamCount { teams: number("teams", head)? },
        "joins" => match head.to_lowercase().as_str() {
            "open" => Step::Joins { open: true },
            "closed" | "close" => Step::Joins { open: false },
            other => return Err(format!("joins are open or closed, not `{other}`")),
        },
        "weight" => {
            let wrong = || format!("a weight is map, gametype or game, its name, then 0-10 or reset (weight map Guardian 10), not `{head}`");
            let (of, rest) = head.split_once(char::is_whitespace).ok_or_else(wrong)?;
            let (target, value) = rest.trim().rsplit_once(char::is_whitespace).ok_or_else(wrong)?;
            let weight = if value.eq_ignore_ascii_case("reset") { None } else { Some(number("a weight", value)?) };
            let of = of.to_lowercase();
            let (name, mode) = if of == "game" {
                let game = Game::parse(target, true)?;
                (game.map, game.mode)
            } else {
                (target.trim().to_owned(), None)
            };
            Step::Weight { of, name, mode, weight }
        }
        "save_forge" => Step::SaveForge { name: (!head.is_empty()).then(|| head.to_owned()) },
        "panel" | "panel_update" => {
            let words: Vec<&str> = head.split_whitespace().collect();
            let Some((id, parts)) = words.split_first() else {
                return Err(format!("`{kind}` names its panel first: {kind} news …"));
            };
            let (slot, color, timeout, progress) = panel_head_parts(parts)?;
            if kind == "panel" {
                let text = text.ok_or_else(|| "a panel's title comes after a colon: panel news side 30s: Tonight's game || a line || buttons: Yes, No".to_owned())?;
                let (title, lines, buttons) = panel_text(text, true)?;
                Step::Panel { id: (*id).to_owned(), title, lines, buttons, progress, slot, color, timeout }
            } else {
                let (_, lines, buttons) = text.map(|t| panel_text(t, false)).transpose()?.unwrap_or_default();
                Step::PanelUpdate { id: (*id).to_owned(), lines, buttons, progress, slot, color, timeout }
            }
        }
        "panel_hide" => Step::PanelHide { id: head.to_owned() },
        "kick" => {
            if !head.is_empty() {
                return Err(format!("a kick's time is kick_for's: kick_for {head}: <reason> (a kick keeps nobody out)"));
            }
            Step::Kick { reason: text_of().map_err(|_| "a kick says why: kick: <reason>".to_owned())? }
        }
        "kick_for" => Step::KickFor { seconds: seconds_of("a kick's time", head)?, reason: text_of().map_err(|_| "a kick says why: kick_for 10m: <reason>".to_owned())? },
        "mute" => {
            let mut silence = Silence::Voice;
            let mut seconds = None;
            for word in head.split_whitespace() {
                if let Some(found) = Silence::parse(word) {
                    silence = found;
                } else {
                    seconds = Some(seconds_of("a mute's time", word)?);
                }
            }
            Step::Mute { silence, seconds, reason: text_of().map_err(|_| "a mute says why: mute voice 10m: <reason>".to_owned())? }
        }
        "say_random" => {
            let texts = text_of()?.split("||").map(|t| t.trim().to_owned()).collect();
            Step::SayRandom { to: where_of(head, names)?, texts }
        }
        "note" => Step::Note { text: text_of()? },
        "voice" => {
            let mut words = head.split_whitespace();
            let which = words.next().unwrap_or("");
            let voice = Voice::parse(which).ok_or_else(|| format!("a voice key is global, team, proximity or all, not `{which}`"))?;
            let on = match words.next().map(str::to_lowercase).as_deref() {
                Some("on") => true,
                Some("off") => false,
                other => return Err(format!("a voice key goes on or off, not `{}`", other.unwrap_or(""))),
            };
            let minutes = match words.next() {
                Some(time) => {
                    let seconds = seconds_of("a voice key's time", time)?;
                    if seconds % 60 != 0 {
                        return Err(format!("a voice key's time is whole minutes, not `{time}`"));
                    }
                    Some(seconds / 60)
                }
                None => None,
            };
            Step::Voice { voice, on, minutes }
        }
        "count" => {
            let (counter, rest) = Counter::parse(head)?;
            Step::Count { counter, change: Change::parse(rest)? }
        }
        "mark" => {
            let (mark, whom, time, here) = mark_words(head)?;
            Step::Mark { mark, whom, seconds: time.flatten(), here }
        }
        "unmark" => {
            let (mark, whom, time, here) = mark_words(head)?;
            if time.is_some() {
                return Err("`unmark` takes no time: unmark <name> <whom> [here]".to_owned());
            }
            Step::Unmark { mark, whom, here }
        }
        "move_player" => Step::MovePlayer { team: head.to_owned() },
        "wait" => Step::Wait { seconds: number("a wait's seconds", head.trim_end_matches('s'))? },
        "post" => {
            let channel = channel(head, names)?;
            let text = text_of()?;
            if channel.is_empty() {
                // Checked as one with a channel would be; the channel is the editor's to fill
                let checked = Step::Post { channel: "1".to_owned(), text }.checked()?;
                let Step::Post { text, .. } = checked else { unreachable!("a post checks into a post") };
                return Ok(Step::Post { channel: String::new(), text });
            }
            Step::Post { channel, text }
        }
        other => return Err(format!("`{other}` isn't a THEN Huragok has: it's one of {}", STEPS.join(", "))),
    };
    step.checked()
}

// ---- limits and servers ------------------------------------------------------------------------------------------

/// The limits and zone as a line: `cooldown 30, per_hour 60, zone local`, and for a rule that changes a live setting its
/// restart switch (`restart reset` or `restart keep`).
pub fn limits_line(rule: &EventRule) -> String {
    let restart = if rule.changes_live() || !rule.reset_at_restart { format!(", restart {}", if rule.reset_at_restart { "reset" } else { "keep" }) } else { String::new() };
    let per_hour = if rule.per_hour == 0 { "none".to_owned() } else { rule.per_hour.to_string() };
    format!("cooldown {}, per_hour {per_hour}, zone {}{restart}", rule.cooldown, rule.zone.as_deref().unwrap_or("local"))
}

/// The limits and zone read from a line (or lines) onto a rule: what isn't named stays.
pub fn limits(text: &str, rule: &mut EventRule) -> Result<(), String> {
    for part in text.split([',', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let (key, value) = split(part);
        match key.as_str() {
            "cooldown" => rule.cooldown = number("a cooldown", value.trim_end_matches('s'))?,
            // None: no most (0)
            "per_hour" if value.eq_ignore_ascii_case("none") => rule.per_hour = 0,
            "per_hour" => rule.per_hour = number("the most an hour", value)?,
            "zone" => rule.zone = (!value.eq_ignore_ascii_case("local") && !value.is_empty()).then(|| value.to_owned()),
            "restart" => {
                rule.reset_at_restart = match value.to_lowercase().as_str() {
                    "reset" | "put_back" => true,
                    "keep" | "kept" => false,
                    other => return Err(format!("restart is reset (what the rule changed goes back at the server's next restart) or keep, not `{other}`")),
                }
            }
            other => return Err(format!("`{other}` isn't a limit: cooldown, per_hour, zone or restart")),
        }
    }
    Ok(())
}

/// What a rule on no server runs on (every one unticked, or its servers removed), as a line writes it: an empty line is
/// every server.
pub const NOWHERE: &str = "nowhere";

/// Where it runs as a line: `every server`, `Alpha, Bravo`, or `nowhere` (no server).
pub fn servers_line(scope: &Scope, names: &Names<'_>) -> String {
    match scope {
        Scope::Every => "every server".to_owned(),
        Scope::Some(list) if list.is_empty() => NOWHERE.to_owned(),
        Scope::Some(list) => list.iter().map(|id| server_name(*id, names)).collect::<Vec<_>>().join(", "),
    }
}

/// Where it runs, read from a line.
pub fn servers(text: &str, names: &Names<'_>) -> Result<Scope, String> {
    let text = text.trim();
    if text.is_empty() || ["every server", "every", "all"].iter().any(|w| text.eq_ignore_ascii_case(w)) {
        return Ok(Scope::Every);
    }
    if text.eq_ignore_ascii_case(NOWHERE) {
        return Ok(Scope::Some(Vec::new()));
    }
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| server(s, names)).collect::<Result<Vec<_>, _>>().map(Scope::Some)
}

/// Conditions, one a line (blank lines and `none` skipped): what's wrong names its line. An `any_of` line alone takes
/// the `or` lines right after it as its alternatives, and so does a `not any_of` line (as [`condition_line`] writes one).
pub fn conditions(text: &str, names: &Names<'_>) -> Result<Vec<Condition>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("none")).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let first = at + 1;
        let (kind, rest) = split(line);
        if kind == "or" {
            return Err(format!("ONLY IF, line {first}: an `or` line follows an `any_of` line (or another `or`)"));
        }
        let turned = kind == "not" && split(rest) == ("any_of".to_owned(), "");
        if (kind == "any_of" && rest.is_empty()) || turned {
            let mut alternatives = Vec::new();
            at += 1;
            while at < lines.len() && split(lines[at]).0 == "or" {
                let (_, alternative) = split(lines[at]);
                alternatives.push(condition(alternative, names).map_err(|why| format!("ONLY IF, line {}: {why}", at + 1))?);
                at += 1;
            }
            let any = Condition::AnyOf { conditions: alternatives };
            let any = if turned { Condition::Not { condition: Box::new(any) } } else { any };
            out.push(any.checked().map_err(|why| format!("ONLY IF, line {first}: {why}"))?);
            continue;
        }
        out.push(condition(line, names).map_err(|why| format!("ONLY IF, line {first}: {why}"))?);
        at += 1;
    }
    Ok(out)
}

/// Steps, one a line (blank lines skipped): what's wrong names its line. A line starting `otherwise:` is refused: read
/// THEN and OTHERWISE together with [`then_and_otherwise`].
pub fn steps(text: &str, names: &Names<'_>) -> Result<Vec<Step>, String> {
    let (then, otherwise) = then_and_otherwise(text, names)?;
    if !otherwise.is_empty() {
        return Err("an `otherwise:` line goes with the rule's THEN lines".to_owned());
    }
    Ok(then)
}

/// THEN's steps and OTHERWISE's, from one set of lines: each line starting `otherwise:` is an OTHERWISE step, the
/// rest THEN's, each in its order.
pub fn then_and_otherwise(text: &str, names: &Names<'_>) -> Result<(Vec<Step>, Vec<Step>), String> {
    let (mut then, mut otherwise) = (Vec::new(), Vec::new());
    for (n, line) in text.lines().map(str::trim).filter(|l| !l.is_empty()).enumerate() {
        let lower = line.to_lowercase();
        if let Some(rest) = lower.strip_prefix(OTHERWISE).map(|_| line[OTHERWISE.len()..].trim()) {
            otherwise.push(step(rest, names).map_err(|why| format!("OTHERWISE, line {}: {why}", n + 1))?);
        } else {
            then.push(step(line, names).map_err(|why| format!("THEN, line {}: {why}", n + 1))?);
        }
    }
    Ok((then, otherwise))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<T>(f: impl FnOnce(&Names<'_>) -> T) -> T {
        let servers = vec![(1, "Alpha".to_owned()), (2, "Big Team".to_owned())];
        let channels = vec![("123456789012345678".to_owned(), "staff".to_owned())];
        f(&Names { servers: &servers, channels: &channels })
    }

    #[test]
    fn every_block_written_as_a_line_reads_back_the_same() {
        with(|names| {
            let triggers = [
                Trigger::Join,
                Trigger::Medal { medals: vec![] },
                Trigger::Medal { medals: vec!["Double Kill".into(), "Killjoy".into()] },
                Trigger::KillsReached { kills: 25 },
                Trigger::FrameRateUnder { fps: 30 },
                Trigger::FrameRateBack { fps: 55 },
                Trigger::Vote { subject: None },
                Trigger::Vote { subject: Some("kick".into()) },
                Trigger::Down { seconds: 120 },
                Trigger::PlayersUpTo { players: 8 },
                Trigger::PlayersUnder { players: 3 },
                Trigger::Every { minutes: 30 },
                Trigger::At { clock: "0 20 * * 5".into() },
                Trigger::GameEnd,
            ];
            for t in triggers {
                assert_eq!(trigger(&trigger_line(&t)).unwrap(), t, "{}", trigger_line(&t));
            }
            let conditions = [
                Condition::Players { server: None, at_least: 1, at_most: 128 },
                Condition::Players { server: Some(2), at_least: 0, at_most: 4 },
                Condition::StaffOn { rank: Rank::Moderator, place: Place::Any, on: true },
                Condition::StaffOn { rank: Rank::Admin, place: Place::Others, on: false },
                Condition::PlayerRank { rank: Rank::Member, or_above: true },
                Condition::PlayerRank { rank: Rank::Player, or_above: false },
                Condition::Kd { kd: 2.5, kills: 10 },
                Condition::Day { days: vec![Day::Saturday, Day::Sunday] },
                Condition::Time { from: "18:00".into(), to: "23:59".into() },
                Condition::FrameRateUnder { fps: 40 },
                Condition::Map { words: "guardian".into() },
                Condition::Mode { words: "team slayer".into() },
                Condition::ServerIs { server: 2, state: ServerState::Full },
                Condition::TeamsUneven { gap: 2 },
            ];
            for c in conditions {
                assert_eq!(condition(&condition_line(&c, names), names).unwrap(), c, "{}", condition_line(&c, names));
            }
            let steps = [
                Step::Say { to: Where::Here, text: "Hi {player}: welcome".into(), color: None },
                Step::Say { to: Where::Every, text: "x".into(), color: None },
                Step::Say { to: Where::Others, text: "x".into(), color: None },
                Step::Say { to: Where::Server(2), text: "x".into(), color: None },
                Step::SayInTurn { to: Where::Here, texts: vec!["one".into(), "two".into()] },
                Step::TellPlayer { text: "hello".into() },
                Step::TellStaff { rank: Rank::Moderator, place: Place::Here, text: "look".into() },
                Step::CancelVote,
                Step::Shuffle,
                Step::MovePlayer { team: "blue".into() },
                Step::Wait { seconds: 10 },
                Step::Post { channel: "123456789012345678".into(), text: "{server} is full".into() },
                Step::Post { channel: "999999999999999999".into(), text: "x".into() },
            ];
            for s in steps {
                assert_eq!(step(&step_line(&s, names), names).unwrap(), s, "{}", step_line(&s, names));
            }
        });
    }

    #[test]
    fn lines_are_read_kindly_and_whats_wrong_is_said() {
        with(|names| {
            assert_eq!(trigger(" First-Kill ").unwrap(), Trigger::FirstKill);
            assert!(trigger("weapon sniper").unwrap_err().contains("isn't a WHEN Huragok has"));
            assert!(trigger("every 0").unwrap_err().contains("minutes goes from 1"));
            assert!(trigger("join now").unwrap_err().contains("takes nothing after it"));
            assert_eq!(condition("players 2-10 on big team", names).unwrap(), Condition::Players { server: Some(2), at_least: 2, at_most: 10 });
            assert!(condition("players 2-10 on Zulu", names).unwrap_err().contains("no server called `Zulu`"));
            assert_eq!(condition("players 2-10 ON alpha", names).unwrap(), Condition::Players { server: Some(1), at_least: 2, at_most: 10 });
            assert_eq!(condition("day Saturday, Sunday", names).unwrap(), Condition::Day { days: vec![Day::Saturday, Day::Sunday] });
            assert_eq!(condition("staff_on admin", names).unwrap(), Condition::StaffOn { rank: Rank::Admin, place: Place::Any, on: true });
            assert_eq!(condition("Teams-Uneven 3", names).unwrap(), Condition::TeamsUneven { gap: 3 });
            assert!(condition("teams_uneven", names).unwrap_err().contains("a gap between the teams is a whole number"));
            assert!(condition("teams_uneven 0", names).unwrap_err().contains("goes from 1 to 127"));
            assert_eq!(step("post #STAFF: hi", names).unwrap(), Step::Post { channel: "123456789012345678".into(), text: "hi".into() });
            assert_eq!(step("post: {server} filled up", names).unwrap(), Step::Post { channel: String::new(), text: "{server} filled up".into() }, "the channel's the editor's to pick");
            assert!(step("post #general: hi", names).unwrap_err().contains("can't post in a channel called #general"));
            assert!(step("say hi", names).unwrap_err().contains("after a colon"));
            assert!(step("say: {nope}", names).unwrap_err().contains("{nope} isn't a placeholder"));
            assert_eq!(step("say on Alpha: time: {time}", names).unwrap(), Step::Say { to: Where::Server(1), text: "time: {time}".into(), color: None }, "the text may hold a colon");
            assert_eq!(step("wait 30s", names).unwrap(), Step::Wait { seconds: 30 });
            assert!(steps("say: a\n\nban: b", names).unwrap_err().starts_with("THEN, line 2: `ban` isn't a THEN"), "a rule never bans");
            assert_eq!(conditions("none", names).unwrap(), Vec::new());
            assert_eq!(servers("alpha, Big Team", names).unwrap(), Scope::Some(vec![1, 2]));
            assert_eq!(servers("every server", names).unwrap(), Scope::Every);
            let mut rule = EventRule::new("x", Trigger::Join, vec![Step::Shuffle]);
            limits("cooldown 30s, per_hour 5, zone Europe/London", &mut rule).unwrap();
            assert_eq!((rule.cooldown, rule.per_hour, rule.zone.as_deref()), (30, 5, Some("Europe/London")));
            assert_eq!(limits_line(&rule), "cooldown 30, per_hour 5, zone Europe/London");
            limits("zone local", &mut rule).unwrap();
            assert_eq!(rule.zone, None);
            assert!(limits("speed 3", &mut rule).is_err());
        });
    }

    #[test]
    fn every_block_of_the_next_round_written_as_a_line_reads_back_the_same() {
        use crate::event_rules::{Change, Counter, CounterOf, Reset, Silence, Someone, Span, Voice, Whom};
        use crate::rank::Rank;
        let kills_today = Counter { name: "kills_today".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Daily };
        with(|names| {
            let triggers = [
                Trigger::Chat { words: vec!["gg".into(), "good game".into()], channel: None },
                Trigger::Chat { words: vec!["gl hf".into()], channel: Some("team".into()) },
                Trigger::FirstJoin,
                Trigger::BackAfter { days: 30 },
                Trigger::NewName,
                Trigger::OnFor { minutes: 60 },
                Trigger::Death,
                Trigger::Suicide,
                Trigger::TeamChanged,
                Trigger::RankGiven { rank: None },
                Trigger::RankGiven { rank: Some(Rank::Member) },
                Trigger::RankTaken,
                Trigger::Linked,
                Trigger::Cheat,
                Trigger::ServerStarted,
                Trigger::ServerRestarted,
                Trigger::UpdateWaiting,
                Trigger::Counter { counter: kills_today.clone(), value: 50 },
            ];
            for t in triggers {
                assert_eq!(trigger(&trigger_line(&t)).unwrap(), t, "{}", trigger_line(&t));
            }
            let id = "ab".repeat(32);
            let conditions = [
                Condition::Not { condition: Box::new(Condition::PlayerId { ids: vec![id.clone()] }) },
                Condition::NameIs { name: "John Halo".into() },
                Condition::NameIs { name: "*halo*".into() },
                Condition::NameHas { words: "halo master".into() },
                Condition::Marked { mark: "kick_voted".into(), whom: Whom::pair(Someone::Player, Someone::Target), here: false },
                Condition::Marked { mark: "regulars".into(), whom: Whom::one(Someone::Player), here: true },
                Condition::FirstTime,
                Condition::Visits { span: Span::at_least(100) },
                Condition::KnownFor { days: 30 },
                Condition::Linked,
                Condition::Team { team: "red".into() },
                Condition::Alive,
                Condition::Kills { span: Span::at_least(10) },
                Condition::Deaths { span: Span::at_most(5) },
                Condition::Betrayals { span: Span::at_least(3) },
                Condition::Suicides { span: Span::between(2, 4) },
                Condition::Muted,
                Condition::Strikes { span: Span::at_least(1) },
                Condition::Counter { counter: kills_today.clone(), span: Span::at_least(10) },
                Condition::Chance { percent: 25 },
                Condition::Date { from: "12-24".into(), to: "12-26".into() },
                Condition::Phase { phase: "lobby".into() },
                Condition::TeamSize { team: "red".into(), span: Span::at_least(4) },
                Condition::TargetRank { rank: Rank::Member, or_above: true },
            ];
            for c in conditions {
                let line = condition_line(&c, names);
                assert_eq!(condition(&line, names).unwrap(), c, "{line}");
                assert_eq!(super::conditions(&line, names).unwrap(), std::slice::from_ref(&c), "{line}, in lines");
            }
            // any_of: written as lines, read back from them
            let any = Condition::AnyOf { conditions: vec![Condition::FirstTime, Condition::Not { condition: Box::new(Condition::Linked) }] };
            let written = condition_line(&any, names);
            assert_eq!(written, "any_of\nor first_time\nor not linked");
            assert_eq!(super::conditions(&format!("players 1-16\n{written}\nmuted"), names).unwrap(), [Condition::Players { server: None, at_least: 1, at_most: 16 }, any.clone(), Condition::Muted]);
            assert_eq!(condition("any_of first_time || not linked", names).unwrap(), any, "on one line too");
            assert!(super::conditions("or muted", names).unwrap_err().contains("follows an `any_of` line"));
            assert!(super::conditions("any_of\nor muted", names).unwrap_err().contains("2 to 8"));
            let steps = [
                Step::Kick { reason: "You are not the real John Halo".into() },
                Step::KickFor { seconds: 600, reason: "Cool off, {player}".into() },
                Step::Mute { silence: Silence::Voice, seconds: Some(600), reason: "x".into() },
                Step::Mute { silence: Silence::All, seconds: None, reason: "x".into() },
                Step::SayRandom { to: Where::Every, texts: vec!["one".into(), "two".into()] },
                Step::Note { text: "seen with the John Halo name".into() },
                Step::Balance,
                Step::Voice { voice: Voice::Global, on: false, minutes: Some(10) },
                Step::Voice { voice: Voice::Proximity, on: true, minutes: None },
                Step::Count { counter: kills_today.clone(), change: Change::By(1) },
                Step::Count { counter: kills_today.clone(), change: Change::To(0) },
                Step::Mark { mark: "kick_voted".into(), whom: Whom::pair(Someone::Player, Someone::Target), seconds: Some(3600), here: false },
                Step::Mark { mark: "regulars".into(), whom: Whom::one(Someone::Player), seconds: None, here: true },
                Step::Unmark { mark: "regulars".into(), whom: Whom::one(Someone::Player), here: false },
            ];
            for s in steps {
                assert_eq!(step(&step_line(&s, names), names).unwrap(), s, "{}", step_line(&s, names));
            }
            let (then, otherwise) = then_and_otherwise("cancel_vote\nOtherwise: mark kick_voted player+target 1h", names).unwrap();
            assert_eq!((then.len(), otherwise.len()), (1, 1));
            assert_eq!(otherwise_line(&otherwise[0], names), "otherwise: mark kick_voted player+target 1h");
            assert!(super::steps("otherwise: balance", names).unwrap_err().contains("goes with the rule's THEN lines"));
            assert!(step("kick 10m: x", names).unwrap_err().contains("kick_for"), "a plain kick keeps nobody out");
            assert!(step("kick", names).unwrap_err().contains("says why"));
            assert!(step("voice global maybe", names).unwrap_err().contains("on or off"));
            assert!(condition("not not linked", names).unwrap_err().contains("not not"));
        });
    }

    #[test]
    fn every_block_of_tiers_b_and_c_written_as_a_line_reads_back_the_same() {
        let game = |map: &str, mode: Option<&str>| Game { map: map.into(), mode: mode.map(str::to_owned) };
        with(|names| {
            let triggers = [
                Trigger::VoteEnded { state: None, subject: None },
                Trigger::VoteEnded { state: Some(VoteEnd::Passed), subject: None },
                Trigger::VoteEnded { state: Some(VoteEnd::Cancelled), subject: Some("kick".into()) },
                Trigger::VoteEnded { state: None, subject: Some("endgame".into()) },
                Trigger::Refused,
                Trigger::TeamScore { score: 50 },
                Trigger::PollAnswered { answer: None },
                Trigger::PollAnswered { answer: Some("Capture the Flag".into()) },
                Trigger::VoteGate { subject: None },
                Trigger::VoteGate { subject: Some("kick".into()) },
            ];
            for t in triggers {
                assert_eq!(trigger(&trigger_line(&t)).unwrap(), t, "{}", trigger_line(&t));
            }
            let conditions = [
                Condition::Tag { tag: "ABC".into() },
                Condition::Device { devices: vec!["a1b2c3".into(), "none".into()] },
                Condition::Score { team: "red".into(), span: Span::at_least(40) },
                Condition::ScoreGap { span: Span::at_least(10) },
                Condition::NextIs { words: "guardian".into() },
            ];
            for c in conditions {
                let line = condition_line(&c, names);
                assert_eq!(condition(&line, names).unwrap(), c, "{line}");
            }
            let steps = [
                Step::Say { to: Where::Here, text: "x".into(), color: Some("#33aaff".into()) },
                Step::Say { to: Where::Every, text: "x".into(), color: Some("#00ffff".into()) },
                Step::Say { to: Where::Server(2), text: "on: {time}".into(), color: Some("#ff69b4".into()) },
                Step::Poll { seconds: 60, question: "Next one?".into(), answers: vec!["Slayer".into(), "Oddball".into()] },
                Step::Dm { text: "Thanks for playing, {player}".into() },
                Step::AllowVote,
                Step::DenyVote { reason: "Not yet ({left} left)".into() },
                Step::StartVote { vote: "endround".into() },
                Step::StartVote { vote: "kick".into() },
                Step::PassVote,
                Step::NextMap { game: Some(game("Guardian", Some("Slayer"))) },
                Step::NextMap { game: Some(game("Last Resort", Some("Capture the Flag"))) },
                Step::NextMap { game: Some(game("workshop:3850363520/Test Island", Some("Slayer"))) },
                Step::NextMap { game: Some(game("Guardian", None)) },
                Step::NextMap { game: None },
                Step::QueueAdd { game: game("Foundry", None) },
                Step::QueueClear,
                Step::Load { game: game("Narrows", Some("Oddball")) },
                Step::Next,
                Step::Replay,
                Step::EndRound,
                Step::EndGame,
                Step::Forge { switch: "gravity".into(), value: "50".into() },
                Step::Forge { switch: "noclip".into(), value: "on".into() },
                Step::Forge { switch: "atmosphere".into(), value: "fog=off".into() },
                Step::ServerName { text: "{server} ({players}/{slots} on)".into() },
                Step::MaxPing { ms: Some(150) },
                Step::MaxPing { ms: None },
                Step::TeamCount { teams: 4 },
                Step::Joins { open: false },
                Step::Joins { open: true },
                Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight: Some(10) },
                Step::Weight { of: "gametype".into(), name: "Oddball".into(), mode: None, weight: Some(0) },
                Step::Weight { of: "game".into(), name: "Guardian".into(), mode: Some("Slayer".into()), weight: None },
                Step::Weight { of: "map".into(), name: "Last Resort".into(), mode: None, weight: None },
                Step::Weight { of: "game".into(), name: "Last Resort".into(), mode: Some("Capture the Flag".into()), weight: Some(5) },
                Step::SaveState,
                Step::SaveForge { name: None },
                Step::SaveForge { name: Some("Night Build".into()) },
                Step::RestartWhenEmpty,
                Step::RestartAfterGame,
            ];
            for s in steps {
                assert_eq!(step(&step_line(&s, names), names).unwrap(), s, "{}", step_line(&s, names));
            }
            // Every step kind is written and read by its line
            let mut seen: Vec<&str> = STEPS.to_vec();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), STEPS.len());
            // The restart switch rides in the limits line, for a rule that changes a live setting
            let mut rule = EventRule::new("Name", Trigger::Every { minutes: 1 }, vec![Step::ServerName { text: "x".into() }]);
            assert_eq!(limits_line(&rule), "cooldown 0, per_hour 120, zone local, restart reset");
            limits("restart keep", &mut rule).unwrap();
            assert!(!rule.reset_at_restart);
            assert_eq!(limits_line(&rule), "cooldown 0, per_hour 120, zone local, restart keep");
            assert!(limits("restart sometimes", &mut rule).unwrap_err().contains("reset"));
            assert_eq!(limits_line(&EventRule::new("x", Trigger::Join, vec![Step::Balance])), "cooldown 0, per_hour 120, zone local", "said only for a live setting");
            // What's refused as it's read
            assert!(step("poll 60: Next? || Slayer || Oddball | say hi", names).unwrap_err().contains("as a command"), "an answer never runs a command");
            assert!(step("poll 5: Next? || A || B", names).unwrap_err().contains("10 to 300"));
            assert!(step("poll 60: Next? || A", names).unwrap_err().contains("2 to 6"));
            assert!(step("say #ff0000: alarm", names).unwrap_err().contains("game's own warnings"));
            assert!(step("say #33aa: x", names).unwrap_err().contains("#RRGGBB"));
            assert!(step("load Guardian", names).unwrap_err().contains("write both"));
            assert!(step("next_map Last Resort Capture the Flag", names).unwrap_err().contains("||"));
            assert!(step("forge gravity 900", names).unwrap_err().contains("10 to 500"));
            assert!(step("team_count 65", names).unwrap_err().contains("2 to 64"));
            assert!(step("weight map Guardian 11", names).unwrap_err().contains("0 to 10"));
            assert!(step("weight game Guardian 5", names).unwrap_err().contains("write both"));
            assert!(step("save_forge bad/name", names).unwrap_err().contains("letters, digits"));
            assert!(step("start_vote mutiny", names).unwrap_err().contains("endround"));
            assert!(step("deny_vote", names).unwrap_err().contains("says why"));
            assert!(step("password secret", names).unwrap_err().contains("isn't a THEN"), "safety 9: never a password");
            assert!(step("quit", names).is_err() && step("reload", names).is_err(), "safety 9: never quit or reload");
            assert!(condition("device two words", names).is_err());
            assert!(trigger("vote_ended passed kick endgame").unwrap_err().contains("subject"));
        });
    }

    #[test]
    fn bots_and_panels_written_as_lines_read_back_the_same_and_a_button_never_runs_a_command() {
        with(|names| {
            for t in [
                Trigger::BotJoin { name: None },
                Trigger::BotJoin { name: Some("DJ1".into()) },
                Trigger::BotLeave { name: Some("Two Words".into()) },
                Trigger::PanelPress { panel: None, button: None },
                Trigger::PanelPress { panel: Some("news".into()), button: None },
                Trigger::PanelPress { panel: Some("news".into()), button: Some("Yes please".into()) },
            ] {
                assert_eq!(trigger(&trigger_line(&t)).unwrap(), t, "{}", trigger_line(&t));
            }
            assert_eq!(trigger("bot_join any").unwrap(), Trigger::BotJoin { name: None });
            assert!(trigger("panel_press news! Yes").unwrap_err().contains("panel's id"));
            assert_eq!(trigger("panel_press news Two words").unwrap(), Trigger::PanelPress { panel: Some("news".into()), button: Some("Two words".into()) }, "a label after the id, spaces and all");
            assert!(trigger("panel_press news Yes=say hi").unwrap_err().contains("as a command"), "a press is named by a label, never a command");
            let full = Step::Panel {
                id: "news".into(),
                title: "Tonight: {map}".into(),
                lines: vec!["one".into(), "two: {players}".into()],
                buttons: vec!["Yes".into(), "No: never".into()],
                progress: Some("{count:votes}".into()),
                slot: Some("side".into()),
                color: Some("#33aaff".into()),
                timeout: Some(30),
            };
            let line = step_line(&full, names);
            assert_eq!(line, "panel news side #33aaff 30s progress {count:votes}: Tonight: {map} || one || two: {players} || buttons: Yes, No: never");
            assert_eq!(step(&line, names).unwrap(), full);
            let bare = Step::Panel { id: "n".into(), title: "T".into(), lines: vec![], buttons: vec![], progress: None, slot: None, color: Some("off".into()), timeout: Some(0) };
            assert_eq!(step_line(&bare, names), "panel n color off stays: T");
            assert_eq!(step(&step_line(&bare, names), names).unwrap(), bare);
            let update = Step::PanelUpdate { id: "news".into(), lines: vec![], buttons: vec![], progress: Some("40".into()), slot: None, color: None, timeout: None };
            assert_eq!(step_line(&update, names), "panel_update news progress 40");
            assert_eq!(step(&step_line(&update, names), names).unwrap(), update);
            let buttons = Step::PanelUpdate { id: "news".into(), lines: vec![], buttons: vec!["A".into(), "B".into()], progress: None, slot: None, color: None, timeout: None };
            assert_eq!(step_line(&buttons, names), "panel_update news: buttons: A, B");
            assert_eq!(step(&step_line(&buttons, names), names).unwrap(), buttons);
            assert_eq!(step("panel_hide news", names).unwrap(), Step::PanelHide { id: "news".into() });
            // In any order, any case
            assert_eq!(step("panel news PROGRESS 40 5m Top: T || buttons: Yes", names).unwrap(), step("panel news top 5m progress 40: T || buttons: Yes", names).unwrap());
            // What's refused as it's read
            assert!(step("panel news: T || buttons: Yes=say hi", names).unwrap_err().contains("as a command"), "a label never carries a command");
            assert!(step("panel news: T || buttons: =kick x", names).is_err());
            assert!(step("panel news", names).unwrap_err().contains("title comes after a colon"));
            assert!(step("panel news side:", names).unwrap_err().contains("title"));
            assert!(step("panel news bottom: T", names).unwrap_err().contains("not `bottom`"));
            assert!(step("panel news progress 101: T", names).unwrap_err().contains("0 to 100"));
            assert!(step("panel news progress: T", names).is_err());
            assert!(step("panel news: T || 1 || 2 || 3 || 4 || 5", names).unwrap_err().contains("4 lines at most"));
            assert!(step("panel news: T || buttons: 1, 2, 3, 4, 5, 6, 7", names).unwrap_err().contains("6 buttons at most"));
            assert!(step("panel news: T || buttons: Yes, yes", names).unwrap_err().contains("their own label"));
            assert!(step("panel two words: T", names).unwrap_err().contains("not `words`"), "an id is one word: what follows it is a part");
            // The server reads a title by its place: one that looks like a part is only words (seen on 0.10.15)
            assert!(step("panel news: button:Yes=kick x", names).is_ok());
            assert!(step("panel_update news", names).unwrap_err().contains("changes something"));
            assert!(step("panel_hide two words", names).is_err());
        });
    }

    #[test]
    fn a_players_line_is_read_without_panicking_whatever_its_letters() {
        // "İ" is 2 bytes and lower-cases to "i̇", 3 bytes; the Kelvin sign is 3 and lower-cases to "k", 1: a " on "
        // found in the full lower case sits a byte off from the line's own, and slicing there split a letter
        let servers = vec![(1, "Ärger".to_owned()), (2, "Kelvin".to_owned())];
        let channels: Vec<(String, String)> = Vec::new();
        let names = Names { servers: &servers, channels: &channels };
        assert!(condition("players İ1-16 on Ärger", &names).unwrap_err().contains("at least"), "a range that isn't one is refused in words");
        assert!(condition("players \u{212a}1-16 on Kelvin", &names).is_err());
        assert_eq!(condition("players 1-16 on Ärger", &names).unwrap(), Condition::Players { server: Some(1), at_least: 1, at_most: 16 });
    }
}
