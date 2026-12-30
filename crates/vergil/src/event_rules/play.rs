//! The parts tiers B and C share (`design/event-rules-next.md`, built on `design/event-rules-research.md`, R4-R14):
//! how a vote ends ([`VoteEnd`]), a game as a map and a mode ([`Game`]), and the words each console step takes,
//! checked here as a rule is kept because the server checks little of it itself: a colour `say --color` takes (R7), a
//! poll's answers (R5: an answer never runs a command), the votes `startvote` calls (R9), Forge's switches and their
//! values (R12: the server takes any value), a weight's name and number (R13: the server takes any name), a Forge
//! save's name in the server's own terms with a `rule-` prefix (R14), a ping limit and a team count.

use serde::{Deserialize, Serialize};

use super::words;

/// How a players' vote ended (R4: the `vote` event's states after `called`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoteEnd {
    /// It passed.
    Passed,
    /// It failed (not enough yes, or nobody answered in its 30 s).
    Failed,
    /// It was cancelled (`cancelvote`).
    Cancelled,
}

impl VoteEnd {
    /// Every one, in the order the editors offer them.
    pub const ALL: [VoteEnd; 3] = [VoteEnd::Passed, VoteEnd::Failed, VoteEnd::Cancelled];

    /// As a line and the `vote` event write it.
    pub fn word(self) -> &'static str {
        match self {
            VoteEnd::Passed => "passed",
            VoteEnd::Failed => "failed",
            VoteEnd::Cancelled => "cancelled",
        }
    }

    /// From a line's word (or the event's state).
    pub fn parse(word: &str) -> Option<VoteEnd> {
        match word.trim().to_lowercase().as_str() {
            "passed" | "pass" => Some(VoteEnd::Passed),
            "failed" | "fail" => Some(VoteEnd::Failed),
            "cancelled" | "canceled" | "cancel" => Some(VoteEnd::Cancelled),
            _ => None,
        }
    }

    /// In a read-back: "passes".
    pub fn said(self) -> &'static str {
        match self {
            VoteEnd::Passed => "passes",
            VoteEnd::Failed => "fails",
            VoteEnd::Cancelled => "is cancelled",
        }
    }
}

/// A game: a map and, for most steps, a mode (none: the mode played now, as `nextmap` and `queue add` take it).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Game {
    /// The map, as the server names it (`Guardian`, `workshop:<item>/<map>`).
    pub map: String,
    /// The mode (`Slayer`, `Capture the Flag`); none: the one played now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// What separates a map from a mode on a line when either has a space in it: `Last Resort || Capture the Flag`.
pub const GAME_SEPARATOR: &str = " || ";

impl Game {
    /// Itself checked: each name one line of 1 to [`NAME_MOST`] characters, no `|` (a line's separator). The server
    /// says whether it has them (R11: a map it doesn't have is refused in its own words, said in the run).
    pub fn checked(self) -> Result<Game, String> {
        Ok(Game { map: name_of("a map", &self.map)?, mode: self.mode.map(|m| name_of("a mode", &m)).transpose()? })
    }

    /// As a line writes it: `Guardian Slayer`, `Last Resort || Capture the Flag`, `Guardian`, and a map with a space in
    /// it and no mode with the separator after it, `Last Resort ||`, so it isn't read back as a map and a mode (the
    /// editors' audit, 29 December 2026).
    pub fn word(&self) -> String {
        match &self.mode {
            None if self.map.contains(char::is_whitespace) => format!("{}{}", self.map, GAME_SEPARATOR.trim_end()),
            None => self.map.clone(),
            Some(mode) if !self.map.contains(char::is_whitespace) && !mode.contains(char::is_whitespace) => format!("{} {mode}", self.map),
            Some(mode) => format!("{}{GAME_SEPARATOR}{mode}", self.map),
        }
    }

    /// From a line's words: a map and a mode joined by ` || ` (a map and ` ||` alone: that map, no mode), or one or two
    /// words; `mode` whether a mode must be given.
    pub fn parse(text: &str, mode: bool) -> Result<Game, String> {
        let text = text.trim();
        let wrong = || {
            format!("a game is a map, then its mode, with || between them when either has a space (Guardian Slayer, Last Resort || Capture the Flag), not `{text}`")
        };
        let game = match text.split_once("||") {
            // `Last Resort ||`: a map with a space in it, and no mode
            Some((map, rest)) => Game { map: map.trim().to_owned(), mode: Some(rest.trim().to_owned()).filter(|m| !m.is_empty()) },
            None => {
                let words: Vec<&str> = text.split_whitespace().collect();
                match words.as_slice() {
                    [map] => Game { map: (*map).to_owned(), mode: None },
                    [map, mode] => Game { map: (*map).to_owned(), mode: Some((*mode).to_owned()) },
                    _ => return Err(wrong()),
                }
            }
        };
        if mode && game.mode.is_none() {
            return Err(format!("this step plays a map and a mode: write both (Guardian Slayer), not `{text}`"));
        }
        game.checked()
    }

    /// In a read-back and a run: "Slayer on Guardian", "Guardian (in the mode played now)".
    pub fn said(&self) -> String {
        match &self.mode {
            Some(mode) => format!("{mode} on {}", self.map),
            None => format!("{} (in the mode played now)", self.map),
        }
    }
}

/// The longest map, mode or weight name.
pub const NAME_MOST: usize = 64;

/// A map's or a mode's name, checked: one line, 1 to [`NAME_MOST`] characters, no `|`.
pub fn name_of(what: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MOST || name.chars().any(words::hidden) || name.contains('|') {
        return Err(format!("{what}'s name is one line of 1 to {NAME_MOST} characters with no | in it, not `{name}`"));
    }
    Ok(name.to_owned())
}

/// The votes `startvote` calls (R9).
pub const START_VOTES: [&str; 6] = ["endround", "endgame", "shuffle", "balance", "kick", "playlist"];

/// What a `start_vote` calls, in a read-back.
pub fn vote_said(vote: &str) -> &'static str {
    match vote {
        "endround" => "a vote to end the round",
        "endgame" => "a vote to end the game",
        "shuffle" => "a vote to shuffle the teams",
        "balance" => "a vote to balance the teams (the server takes one only between rounds)",
        "kick" => "a vote to kick the player (never staff)",
        _ => "the playlist's ballot",
    }
}

/// Forge's switches `mapswitch` takes (R12, with `freezeai` from the in-game help).
pub const FORGE_SWITCHES: [&str; 9] = ["gravity", "noclip", "walls", "guardians", "respawn", "pause", "sky", "atmosphere", "freezeai"];
/// Gravity's range, in percent (PROPOSED: the server takes any; 50 and 500 were seen taken, R12).
pub const GRAVITY: (u32, u32) = (10, 500);

/// A Forge switch's value, checked by Huragok (the server checks nothing, R12): on or off for the switches that are
/// one or the other; gravity a percentage or off; a sky's name or off; the atmosphere as `<key>=<value>` words or off.
pub fn forge_value(switch: &str, value: &str) -> Result<String, String> {
    let value = value.trim().to_lowercase();
    let word = |v: &str| !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    match switch {
        "noclip" | "walls" | "guardians" | "respawn" | "pause" | "freezeai" => {
            if value == "on" || value == "off" {
                Ok(value)
            } else {
                Err(format!("forge {switch} is on or off, not `{value}`"))
            }
        }
        "gravity" => {
            if value == "off" {
                return Ok(value);
            }
            let percent: u32 = value.trim_end_matches('%').parse().map_err(|_| format!("forge gravity is a percentage ({}-{}) or off, not `{value}`", GRAVITY.0, GRAVITY.1))?;
            if percent < GRAVITY.0 || percent > GRAVITY.1 {
                return Err(format!("forge gravity goes from {} to {} percent (or off), not {percent}", GRAVITY.0, GRAVITY.1));
            }
            Ok(percent.to_string())
        }
        "sky" => {
            if word(&value) {
                Ok(value)
            } else {
                Err(format!("forge sky is a sky's name (letters, digits, _ or -) or off, not `{value}`"))
            }
        }
        "atmosphere" => {
            if value == "off" {
                return Ok(value);
            }
            let pairs: Vec<&str> = value.split_whitespace().collect();
            let fine = !pairs.is_empty() && pairs.len() <= 8 && pairs.iter().all(|p| p.split_once('=').is_some_and(|(k, v)| word(k) && word(v)));
            if fine { Ok(pairs.join(" ")) } else { Err(format!("forge atmosphere is off or <key>=<value> words (fog=off), not `{value}`")) }
        }
        other => Err(format!("`{other}` isn't a Forge switch: {}", FORGE_SWITCHES.join(", "))),
    }
}

/// What a weight is on: a map, a game type, or a map in a mode (`weight map|gametype|game`).
pub const WEIGHT_OF: [&str; 3] = ["map", "gametype", "game"];
/// The most a weight is (R13: 0 through 10).
pub const WEIGHT_MOST: u32 = 10;

/// The ping limit's range, in milliseconds (PROPOSED: the server's own range isn't documented).
pub const PING: (u32, u32) = (20, 1000);
/// `teamcount`'s range (R13: "Usage: teamcount [2-64]").
pub const TEAM_COUNT: (u32, u32) = (2, 64);

/// A poll's answers, the fewest and the most (R5).
pub const POLL_ANSWERS: (usize, usize) = (2, 6);
/// How long a poll stays open, seconds (R5).
pub const POLL_SECONDS: (u32, u32) = (10, 300);

/// A poll's answer, checked: a message (placeholders and all), never with a `|` in it: the server reads
/// `"Label | command"` as an answer that runs the command if it wins, as the console (R5).
pub fn poll_answer(text: &str) -> Result<String, String> {
    if text.contains('|') {
        return Err(format!("a poll's answer has no | in it: the server would run what follows it as a command if it won, not `{}`", text.trim()));
    }
    let text = words::message(text)?;
    if text.chars().count() > 80 {
        return Err("a poll's answer is 80 characters at most".to_owned());
    }
    Ok(text)
}

/// The prefix of every Forge map a rule saves (R14's PROPOSED, taken): a rule never writes over the host's own maps.
pub const SAVE_PREFIX: &str = "rule-";
/// The longest Forge save name the server takes (R14: 1 to 48 characters).
pub const SAVE_MOST: usize = 48;

/// A Forge save's name as the server writes it, `rule-` and all: `rule-<name>`, or with no name the date and time
/// (`rule-2026-12-29 20.05`). Checked in the server's own terms (R14): letters, digits, spaces and `- _ ( ) . ' ! ,`,
/// not starting or ending with a space or a dot, 48 characters at most.
pub fn save_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let whole = if name.to_lowercase().starts_with(SAVE_PREFIX) { name.to_owned() } else { format!("{SAVE_PREFIX}{name}") };
    let allowed = |c: char| c.is_alphanumeric() || " -_().'!,".contains(c);
    if name.is_empty() || !whole.chars().all(allowed) || whole.ends_with(' ') || whole.ends_with('.') || whole.chars().count() > SAVE_MOST {
        return Err(format!(
            "a Forge save's name is letters, digits, spaces and - _ ( ) . ' ! , not ending in a space or a dot, {} characters at most with Huragok's `{SAVE_PREFIX}` before it, not `{name}`",
            SAVE_MOST
        ));
    }
    Ok(whole)
}

/// The colours `say --color` refused when the research tried them (R7, 0.10.15): too dark to read, or a red, an
/// orange or a gold that passes for the game's own warnings. Refused as a rule is kept (the research's PROPOSED); a
/// colour the server still refuses at firing is said in the run, never tried again in another.
pub const COLOURS_REFUSED: [(&str, &str); 17] = [
    ("#000000", "too dark to read in chat"),
    ("#202020", "too dark to read in chat"),
    ("#404040", "too dark to read in chat"),
    ("#606060", "too dark to read in chat"),
    ("#cc3333", "too dark to read in chat"),
    ("#8b0000", "too dark to read in chat"),
    ("#a52a2a", "too dark to read in chat"),
    ("#0000ff", "too dark to read in chat"),
    ("#000080", "too dark to read in chat"),
    ("#4169e1", "too dark to read in chat"),
    ("#008000", "too dark to read in chat"),
    ("#800080", "too dark to read in chat"),
    ("#ff0000", "a red, which passes for the game's own warnings"),
    ("#ff8800", "an orange, which passes for the game's own warnings"),
    ("#ffa500", "an orange, which passes for the game's own warnings"),
    ("#ffd700", "a gold, which passes for the game's own warnings"),
    ("#daa520", "a gold, which passes for the game's own warnings"),
];

/// A `say`'s colour, checked: `#RRGGBB` (kept in lower case), and none the server was seen to refuse (R7).
pub fn colour(text: &str) -> Result<String, String> {
    let colour = text.trim().to_lowercase();
    let hex = colour.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("a colour is #RRGGBB, as #33aaff, not `{}`", text.trim()));
    }
    if let Some((_, why)) = COLOURS_REFUSED.iter().find(|(c, _)| *c == colour) {
        return Err(format!("the server refuses {colour}: {why} (try one such as #33aaff, #00ffff or #ff69b4)"));
    }
    Ok(colour)
}

/// A service tag, checked: 1 to 4 letters or digits, as the game gives them (kept as written; matched in any case).
pub fn tag(text: &str) -> Result<String, String> {
    let tag = text.trim();
    if tag.is_empty() || tag.chars().count() > 4 || !tag.chars().all(|c| c.is_alphanumeric()) {
        return Err(format!("a service tag is 1 to 4 letters or digits, not `{tag}`"));
    }
    Ok(tag.to_owned())
}

/// The word `device` takes for a player the server has no device fingerprint for.
pub const NO_DEVICE: &str = "none";

/// A device fingerprint as `players`' `device` gives it, checked: one word of 1 to 128 characters with no comma, or
/// [`NO_DEVICE`]. What a fingerprint looks like wasn't seen (the research's players had none, R6's transcripts), so only
/// its shape is checked.
pub fn device(text: &str) -> Result<String, String> {
    let device = text.trim();
    if device.eq_ignore_ascii_case(NO_DEVICE) {
        return Ok(NO_DEVICE.to_owned());
    }
    if device.is_empty() || device.chars().count() > 128 || device.chars().any(|c| c.is_whitespace() || c == ',' || words::hidden(c)) {
        return Err(format!("a device is its fingerprint as players shows it (one word), or none, not `{device}`"));
    }
    Ok(device.to_owned())
}

// ---- bots (`design/event-rules-bots-panels.md`, Q3: seen on 0.10.15) ----------------------------------------------

/// The longest bot's name a `bot_join` or `bot_leave` names (PROPOSED: `BOT.md` gives no limit; a player's name rule's).
pub const BOT_NAME_MOST: usize = 40;

/// A bot's name for a `bot_join` or `bot_leave` to match, checked: one line of 1 to [`BOT_NAME_MOST`] characters (any
/// case as it's matched); none, empty or `any`: any bot.
pub fn bot_name(text: Option<&str>) -> Result<Option<String>, String> {
    let Some(name) = text.map(str::trim).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("any")) else { return Ok(None) };
    if name.chars().count() > BOT_NAME_MOST || name.chars().any(words::hidden) {
        return Err(format!("a bot's name is one line of {BOT_NAME_MOST} characters at most, not `{name}`"));
    }
    Ok(Some(name.to_owned()))
}

/// Why a bot left, as `{reason}` says it: its `bot_leave` event's `reason` (seen on 0.10.15): `kick` is kicked, `ban`
/// banned, the words about its role (`This bot's ID holds no role with bots.run on this server.`) lost its role, and
/// none left (it quit, went quiet, or a server stall over 15 s dropped it). Anything else, its words as they came.
pub fn bot_left(reason: Option<&str>) -> String {
    match reason.map(str::trim).filter(|r| !r.is_empty()) {
        None => "left".to_owned(),
        Some(r) if r.eq_ignore_ascii_case("kick") => "kicked".to_owned(),
        Some(r) if r.eq_ignore_ascii_case("ban") => "banned".to_owned(),
        Some(r) if r.contains("bots.run") || r.to_lowercase().contains("role") => "lost its role".to_owned(),
        Some(r) => r.to_owned(),
    }
}

// ---- panels (`design/event-rules-bots-panels.md`, Q5: the console's side seen on 0.10.15) --------------------------

/// The longest panel id (seen on 0.10.15, 29 December 2026: 17 characters refused, "A panel's id is one word of 16
/// characters at most."). The server tells ids apart by case: `hide case` doesn't hide `Case`.
pub const PANEL_ID_MOST: usize = 16;
/// The longest panel title, placeholders filled (seen: 41 refused and 40 taken, "A panel's title is one line of 40
/// characters at most."; an empty or blank one is refused the same).
pub const PANEL_TITLE_MOST: usize = 40;
/// The longest panel line, placeholders filled (seen: 81 refused and 80 taken, "Up to 4 lines of 80 characters."; an
/// empty `line:` is refused the same, and sinks the whole panel).
pub const PANEL_LINE_MOST: usize = 80;
/// A panel's lines, at most (seen: `help panel`, "up to 4 lines").
pub const PANEL_LINES_MOST: usize = 4;
/// A panel's buttons, at most (seen: "Up to 6 buttons of 24 characters.").
pub const PANEL_BUTTONS_MOST: usize = 6;
/// A button's label, 1 to this many characters (seen).
pub const PANEL_LABEL_MOST: usize = 24;
/// A server's panels at once (seen: a fifth is refused, "4 panels show already: hide one first.").
pub const PANELS_MOST: usize = 4;
/// Where a panel shows (seen in the program's own words: "slot: top, side or center").
pub const PANEL_SLOTS: [&str; 3] = ["top", "side", "center"];
/// The longest a panel shows (PROPOSED: a day; 0 is until it's hidden). The server took 90s, 2m, 1h, 1d and 100000s.
pub const PANEL_TIMEOUT_MOST: u32 = 86_400;

/// A panel's id, checked: one word of letters, digits, `-` and `_`, 1 to [`PANEL_ID_MOST`] characters (kept as written).
pub fn panel_id(text: &str) -> Result<String, String> {
    let id = text.trim();
    if id.is_empty() || id.chars().count() > PANEL_ID_MOST || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("a panel's id is one word of letters, digits, - and _, {PANEL_ID_MOST} characters at most, not `{id}`"));
    }
    Ok(id.to_owned())
}

/// A panel's title, checked: a message of 1 to [`PANEL_TITLE_MOST`] characters as written. It goes to the console as an
/// argument of its own, read by its place, so a title such as `button:X=say hi` is only words (seen on 0.10.15, 29
/// December 2026: it showed as the title, with no button).
pub fn panel_title(text: &str) -> Result<String, String> {
    let title = words::message(text).map_err(|why| format!("a panel's title: {why}"))?;
    if title.chars().count() > PANEL_TITLE_MOST {
        return Err(format!("a panel's title is {PANEL_TITLE_MOST} characters at most"));
    }
    Ok(title)
}

/// A panel's line, checked: a message of 1 to [`PANEL_LINE_MOST`] characters as written.
pub fn panel_line(text: &str) -> Result<String, String> {
    let line = words::message(text).map_err(|why| format!("a panel's line: {why}"))?;
    if line.chars().count() > PANEL_LINE_MOST {
        return Err(format!("a panel's line is {PANEL_LINE_MOST} characters at most"));
    }
    Ok(line)
}

/// A button's label, checked: 1 to [`PANEL_LABEL_MOST`] characters as written (placeholders and all), and **never a
/// `=`**: the server reads `button:<label>=<command>` as a button that runs the command as whoever presses it, within
/// their whole role, past every rule safety (`password` included). A rule's buttons are labels only.
pub fn panel_label(text: &str) -> Result<String, String> {
    if text.contains('=') {
        return Err(format!("a button is a label only, with no = in it: the server would run what follows it as a command, as whoever pressed it, not `{}`", text.trim()));
    }
    let label = words::message(text).map_err(|why| format!("a button's label: {why}"))?;
    if label.chars().count() > PANEL_LABEL_MOST {
        return Err(format!("a button's label is 1 to {PANEL_LABEL_MOST} characters, not `{label}`"));
    }
    Ok(label)
}

/// A panel's progress, checked: a whole number from 0 to 100, `{count:<name>}` (a counter's value as it fires, clamped
/// to 0-100), or `off` (no bar).
pub fn panel_progress(text: &str) -> Result<String, String> {
    let text = text.trim();
    let wrong = || format!("a panel's progress is 0 to 100, {{count:<a counter's name>}}, or off, not `{text}`");
    if text.eq_ignore_ascii_case("off") {
        return Ok("off".to_owned());
    }
    if let Some(name) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).and_then(|t| t.strip_prefix(words::COUNT_PREFIX)) {
        let name = super::parts::tidy_name("counter", name).map_err(|_| wrong())?;
        return Ok(format!("{{{}{name}}}", words::COUNT_PREFIX));
    }
    match text.trim_end_matches('%').parse::<u32>() {
        Ok(n) if n <= 100 => Ok(n.to_string()),
        _ => Err(wrong()),
    }
}

/// Where a panel shows, checked: one of [`PANEL_SLOTS`] (`centre` read as `center`).
pub fn panel_slot(text: &str) -> Result<String, String> {
    let slot = text.trim().to_lowercase();
    let slot = if slot == "centre" { "center".to_owned() } else { slot };
    if !PANEL_SLOTS.contains(&slot.as_str()) {
        return Err(format!("a panel shows at the {}, not `{slot}`", PANEL_SLOTS.join(", ")));
    }
    Ok(slot)
}

/// A panel's colour, checked: `#RRGGBB` (kept in lower case) or `off`. The research saw no colour refused for a panel,
/// so none is ([`colour`]'s refusals are chat's).
pub fn panel_colour(text: &str) -> Result<String, String> {
    let colour = text.trim().to_lowercase();
    if colour == "off" {
        return Ok(colour);
    }
    let hex = colour.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("a panel's colour is #RRGGBB, as #33aaff, or off, not `{}`", text.trim()));
    }
    Ok(colour)
}

/// How long a panel shows, as the console takes it: `30s`, `5m` (whole minutes), or `0` (until it's hidden).
pub fn panel_timeout(seconds: u32) -> String {
    match seconds {
        0 => "0".to_owned(),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// A panel's parts besides its id and title, checked (a `panel`'s and a `panel_update`'s).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelParts {
    /// Its lines.
    pub lines: Vec<String>,
    /// Its buttons' labels.
    pub buttons: Vec<String>,
    /// Its progress.
    pub progress: Option<String>,
    /// Its slot.
    pub slot: Option<String>,
    /// Its colour.
    pub color: Option<String>,
    /// How long it shows.
    pub timeout: Option<u32>,
}

impl PanelParts {
    /// Each part checked; the buttons' labels apart from each other in any case (a press read by its label must say
    /// which button).
    pub fn checked(lines: Vec<String>, buttons: Vec<String>, progress: Option<String>, slot: Option<String>, color: Option<String>, timeout: Option<u32>) -> Result<PanelParts, String> {
        if lines.len() > PANEL_LINES_MOST {
            return Err(format!("a panel has {PANEL_LINES_MOST} lines at most, not {}", lines.len()));
        }
        if buttons.len() > PANEL_BUTTONS_MOST {
            return Err(format!("a panel has {PANEL_BUTTONS_MOST} buttons at most, not {}", buttons.len()));
        }
        let lines = lines.iter().map(|l| panel_line(l)).collect::<Result<Vec<_>, _>>()?;
        let buttons = buttons.iter().map(|b| panel_label(b)).collect::<Result<Vec<_>, _>>()?;
        if let Some((n, label)) = buttons.iter().enumerate().find(|(n, b)| buttons[..*n].iter().any(|a| a.eq_ignore_ascii_case(b))) {
            return Err(format!("a panel's buttons each have their own label: button {} is `{label}` again", n + 1));
        }
        let blank = |w: Option<String>| w.map(|w| w.trim().to_owned()).filter(|w| !w.is_empty());
        let progress = blank(progress).map(|p| panel_progress(&p)).transpose()?;
        let slot = blank(slot).map(|s| panel_slot(&s)).transpose()?;
        let color = blank(color).map(|c| panel_colour(&c)).transpose()?;
        if let Some(seconds) = timeout
            && seconds > PANEL_TIMEOUT_MOST
        {
            return Err(format!("a panel shows {} at most (or 0: until it's hidden), not {seconds} s", crate::time::describe_time(u64::from(PANEL_TIMEOUT_MOST))));
        }
        Ok(PanelParts { lines, buttons, progress, slot, color, timeout })
    }

    /// Whether it gives no part at all (a `panel_update` must change something).
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.buttons.is_empty() && self.progress.is_none() && self.slot.is_none() && self.color.is_none() && self.timeout.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panels_parts_are_checked_and_a_button_never_carries_a_command() {
        assert_eq!(panel_id(" news-1_a ").unwrap(), "news-1_a");
        assert!(panel_id("two words").is_err() && panel_id(&"x".repeat(17)).is_err() && panel_id("").is_err() && panel_id("ünï").is_err());
        assert!(panel_label("Yes=say hi").unwrap_err().contains("run what follows it as a command"), "never a command");
        assert!(panel_label("=").is_err() && panel_label("").is_err() && panel_label(&"x".repeat(25)).is_err());
        assert_eq!(panel_label("{player}").unwrap(), "{player}", "placeholders fill a label");
        // Seen on 0.10.15 (29 December 2026): a title is read by its place, 1 to 40 characters; a line 1 to 80
        assert_eq!(panel_title("button:Yes=kick x").unwrap(), "button:Yes=kick x");
        assert!(panel_title(&"t".repeat(41)).is_err() && panel_title(&"t".repeat(40)).is_ok() && panel_title("Tonight: {map}").is_ok());
        assert!(panel_line(&"l".repeat(81)).is_err() && panel_line(&"l".repeat(80)).is_ok());
        assert_eq!(panel_progress("40%").unwrap(), "40");
        assert_eq!(panel_progress("{count:Votes}").unwrap(), "{count:votes}");
        assert_eq!(panel_progress("OFF").unwrap(), "off");
        assert!(panel_progress("101").is_err() && panel_progress("{count:a b}").is_err() && panel_progress("{player}").is_err());
        assert_eq!(panel_slot("Centre").unwrap(), "center");
        assert!(panel_slot("bottom").is_err());
        assert_eq!(panel_colour("#33AAFF").unwrap(), "#33aaff");
        assert_eq!(panel_colour("#ff0000").unwrap(), "#ff0000", "no colour was seen refused for a panel");
        assert!(panel_colour("33aaff").is_err());
        assert_eq!((panel_timeout(0), panel_timeout(30), panel_timeout(300), panel_timeout(7200)), ("0".into(), "30s".into(), "5m".into(), "120m".into()));
        let parts = |buttons: &[&str]| PanelParts::checked(vec![], buttons.iter().map(|b| (*b).to_owned()).collect(), None, None, None, None);
        assert!(parts(&["Yes", "yes"]).unwrap_err().contains("their own label"));
        assert!(parts(&["1", "2", "3", "4", "5", "6", "7"]).unwrap_err().contains("6 buttons at most"));
        assert!(parts(&[]).unwrap().is_empty());
        assert!(PanelParts::checked(vec!["a".into(); 5], vec![], None, None, None, None).unwrap_err().contains("4 lines at most"));
        assert!(PanelParts::checked(vec![], vec![], None, None, None, Some(86_401)).is_err());
    }

    #[test]
    fn a_bots_reason_is_said_in_words_and_left_when_it_has_none() {
        assert_eq!(bot_left(None), "left");
        assert_eq!(bot_left(Some("")), "left");
        assert_eq!(bot_left(Some("kick")), "kicked");
        assert_eq!(bot_left(Some("ban")), "banned");
        assert_eq!(bot_left(Some("This bot's ID holds no role with bots.run on this server.")), "lost its role");
        assert_eq!(bot_left(Some("something new")), "something new");
        assert_eq!(bot_name(Some(" any ")).unwrap(), None);
        assert_eq!(bot_name(Some(" DJ 1 ")).unwrap().as_deref(), Some("DJ 1"));
        assert!(bot_name(Some(&"n".repeat(41))).is_err());
    }

    #[test]
    fn a_game_is_a_map_and_a_mode_with_a_separator_when_either_has_a_space() {
        let read = |text: &str| Game::parse(text, false).unwrap();
        assert_eq!(read("Guardian Slayer"), Game { map: "Guardian".into(), mode: Some("Slayer".into()) });
        assert_eq!(read("Last Resort || Capture the Flag"), Game { map: "Last Resort".into(), mode: Some("Capture the Flag".into()) });
        assert_eq!(read("workshop:3850363520/Test Island || Slayer").map, "workshop:3850363520/Test Island");
        assert_eq!(read("Guardian").mode, None);
        for game in [read("Guardian Slayer"), read("Last Resort || Capture the Flag"), read("Guardian")] {
            assert_eq!(Game::parse(&game.word(), false).unwrap(), game, "{}", game.word());
        }
        assert!(Game::parse("Last Resort Capture the Flag", false).unwrap_err().contains("||"));
        assert!(Game::parse("Guardian", true).unwrap_err().contains("write both"));
        assert_eq!(read("Guardian Slayer").said(), "Slayer on Guardian");
    }

    #[test]
    fn the_values_the_server_takes_blind_are_checked_here() {
        assert_eq!(forge_value("gravity", "50%").unwrap(), "50");
        assert!(forge_value("gravity", "5000").unwrap_err().contains("10 to 500"));
        assert_eq!(forge_value("noclip", "ON").unwrap(), "on");
        assert!(forge_value("walls", "maybe").is_err());
        assert_eq!(forge_value("atmosphere", "fog=off").unwrap(), "fog=off");
        assert!(forge_value("atmosphere", "fog").is_err());
        assert!(forge_value("teleport", "on").unwrap_err().contains("isn't a Forge switch"));
        assert!(poll_answer("Oddball | say hi").unwrap_err().contains("run what follows it as a command"));
        assert_eq!(poll_answer(" Slayer ").unwrap(), "Slayer");
        assert_eq!(save_name("My Map").unwrap(), "rule-My Map");
        assert_eq!(save_name("rule-Night").unwrap(), "rule-Night", "never twice");
        assert!(save_name("bad/name").is_err() && save_name("ends.").is_err() && save_name(&"x".repeat(44)).is_err());
        assert_eq!(colour("#33AAFF").unwrap(), "#33aaff");
        assert!(colour("33aaff").unwrap_err().contains("#RRGGBB"));
        assert!(colour("#ff0000").unwrap_err().contains("game's own warnings"));
        assert!(colour("#404040").unwrap_err().contains("too dark"));
        assert!(tag("ABCDE").is_err() && tag("AB1").is_ok());
        assert_eq!(device("None").unwrap(), "none");
        assert!(device("two words").is_err());
        assert_eq!(VoteEnd::parse("canceled"), Some(VoteEnd::Cancelled), "either spelling");
    }
}
