//! The small parts the next round's blocks share (`design/event-rules-next.md`): whom a mark or a counter is on
//! ([`Someone`], [`Whom`]), a range of numbers open at either end ([`Span`]), a rules' counter ([`Counter`]) and how a
//! step changes it ([`Change`]), what a mute silences ([`Silence`]) and which voice a voice key switches ([`Voice`]).
//! Each is kept in JSON as a word or a small object, and written in a rule's lines as a word or two.

use serde::{Deserialize, Serialize};

/// Someone a trigger carries: its player (a vote's caller, a kill's killer, a death's victim), a vote's target, a
/// kill's killer or its victim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Someone {
    /// The trigger's player.
    Player,
    /// A vote's target (found on the server by the name the vote gives).
    Target,
    /// A kill's or a death's killer.
    Killer,
    /// A kill's or a death's victim.
    Victim,
}

impl Someone {
    /// Every one, in the order the editors offer them.
    pub const ALL: [Someone; 4] = [Someone::Player, Someone::Target, Someone::Killer, Someone::Victim];

    /// As a line writes it.
    pub fn word(self) -> &'static str {
        match self {
            Someone::Player => "player",
            Someone::Target => "target",
            Someone::Killer => "killer",
            Someone::Victim => "victim",
        }
    }

    /// From a line's word.
    pub fn parse(word: &str) -> Option<Someone> {
        Someone::ALL.into_iter().find(|s| s.word() == word.trim().to_lowercase())
    }

    /// In a read-back: "the player", "the vote's target".
    pub fn said(self) -> &'static str {
        match self {
            Someone::Player => "the player",
            Someone::Target => "the vote's target",
            Someone::Killer => "the killer",
            Someone::Victim => "the victim",
        }
    }
}

/// Whom a mark is on: one player, or a pair (the first is who it's on, the second whom it's about). Kept and written
/// as `player` or `player+target`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Whom {
    /// Who it's on.
    pub on: Someone,
    /// Whom it's about, for a pair.
    pub about: Option<Someone>,
}

impl Whom {
    /// One player.
    pub fn one(on: Someone) -> Whom {
        Whom { on, about: None }
    }

    /// A pair.
    pub fn pair(on: Someone, about: Someone) -> Whom {
        Whom { on, about: Some(about) }
    }

    /// As a line writes it: `player`, `player+target`.
    pub fn word(self) -> String {
        match self.about {
            None => self.on.word().to_owned(),
            Some(about) => format!("{}+{}", self.on.word(), about.word()),
        }
    }

    /// From a line's word, or why not.
    pub fn parse(text: &str) -> Result<Whom, String> {
        let text = text.trim();
        let wrong = || format!("whom a mark is on is player, target, killer or victim, or two joined by + (player+target), not `{text}`");
        match text.split_once('+') {
            None => Someone::parse(text).map(Whom::one).ok_or_else(wrong),
            Some((on, about)) => {
                let (on, about) = (Someone::parse(on).ok_or_else(wrong)?, Someone::parse(about).ok_or_else(wrong)?);
                if on == about {
                    return Err(format!("a pair is two people, not {} twice", on.word()));
                }
                Ok(Whom::pair(on, about))
            }
        }
    }

    /// Everyone it names.
    pub fn names(self) -> impl Iterator<Item = Someone> {
        std::iter::once(self.on).chain(self.about)
    }

    /// In a read-back: "the player", "the player about the vote's target".
    pub fn said(self) -> String {
        match self.about {
            None => self.on.said().to_owned(),
            Some(about) => format!("{} about {}", self.on.said(), about.said()),
        }
    }
}

impl Serialize for Whom {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.word())
    }
}

impl<'de> Deserialize<'de> for Whom {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Whom, D::Error> {
        let text = String::deserialize(deserializer)?;
        Whom::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A range of whole numbers, open at either end: `10-` (10 or more), `-5` (5 or fewer), `3-8`, `4` (exactly).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// The least, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub least: Option<i64>,
    /// The most, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
}

impl Span {
    /// `least` or more.
    pub fn at_least(least: i64) -> Span {
        Span { least: Some(least), most: None }
    }

    /// `most` or fewer.
    pub fn at_most(most: i64) -> Span {
        Span { least: None, most: Some(most) }
    }

    /// From `least` to `most`.
    pub fn between(least: i64, most: i64) -> Span {
        Span { least: Some(least), most: Some(most) }
    }

    /// Whether a number is in it.
    pub fn holds(self, value: i64) -> bool {
        self.least.is_none_or(|l| value >= l) && self.most.is_none_or(|m| value <= m)
    }

    /// Itself checked: an end at least, the least no more than the most, both within `low..=high`.
    pub fn checked(self, what: &str, low: i64, high: i64) -> Result<Span, String> {
        if self.least.is_none() && self.most.is_none() {
            return Err(format!("{what} needs a number: as 10- (10 or more), -5 (5 or fewer) or 3-8"));
        }
        for end in [self.least, self.most].into_iter().flatten() {
            if end < low || end > high {
                return Err(format!("{what} goes from {low} to {high}, not {end}"));
            }
        }
        if let (Some(l), Some(m)) = (self.least, self.most)
            && l > m
        {
            return Err(format!("{what} from {l} to {m} can't hold"));
        }
        Ok(self)
    }

    /// As a line writes it: `10-`, `-5`, `3-8`, `4`; one number below 0 as a range of it alone (`-5--5`), as `-5` is 5 or
    /// fewer (the editors' audit, 29 December 2026: it was read back so).
    pub fn word(self) -> String {
        match (self.least, self.most) {
            (Some(l), Some(m)) if l == m && l >= 0 => l.to_string(),
            (Some(l), Some(m)) => format!("{l}-{m}"),
            (Some(l), None) => format!("{l}-"),
            (None, Some(m)) => format!("-{m}"),
            (None, None) => String::new(),
        }
    }

    /// From a line's word, or why not. A minus sign before a number and a range's dash are told apart by place: `-5`
    /// is 5 or fewer, `--5` is -5 or fewer, `-10--5` is -10 to -5.
    pub fn parse(what: &str, text: &str) -> Result<Span, String> {
        let text = text.trim();
        let wrong = || format!("{what} is a number or a range (10-, -5, 3-8), not `{text}`");
        let number = |s: &str| -> Result<i64, String> { s.trim().parse::<i64>().map_err(|_| wrong()) };
        if text.is_empty() {
            return Err(wrong());
        }
        // The range's dash: the first `-` that isn't a number's own sign (a sign starts the text or follows the dash)
        let bytes = text.as_bytes();
        let mut dash = None;
        for (at, b) in bytes.iter().enumerate() {
            if *b == b'-' {
                let sign = at == 0 && bytes.len() > 1 && bytes[1].is_ascii_digit() && text[1..].find('-').is_some();
                if !sign {
                    dash = Some(at);
                    break;
                }
            }
        }
        match dash {
            None => {
                let n = number(text)?;
                Ok(Span::between(n, n))
            }
            Some(at) => {
                let (low, high) = (&text[..at], &text[at + 1..]);
                let least = if low.trim().is_empty() { None } else { Some(number(low)?) };
                let most = if high.trim().is_empty() { None } else { Some(number(high)?) };
                if least.is_none() && most.is_none() {
                    return Err(wrong());
                }
                Ok(Span { least, most })
            }
        }
    }

    /// In a read-back: "10 or more", "5 or fewer", "3 to 8", "exactly 4".
    pub fn said(self) -> String {
        match (self.least, self.most) {
            (Some(l), Some(m)) if l == m => format!("exactly {l}"),
            (Some(l), Some(m)) => format!("{l} to {m}"),
            (Some(l), None) => format!("{l} or more"),
            (None, Some(m)) => format!("{m} or fewer"),
            (None, None) => "any number".to_owned(),
        }
    }
}

/// Whose a counter is: one each player (the trigger's player, or another it carries), one each server, or one for
/// everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CounterOf {
    /// One for each player: this one of the trigger's.
    Each(Someone),
    /// One for each server.
    Server,
    /// One for everything.
    All,
}

impl CounterOf {
    /// As a line writes it.
    pub fn word(self) -> &'static str {
        match self {
            CounterOf::Each(someone) => someone.word(),
            CounterOf::Server => "server",
            CounterOf::All => "all",
        }
    }

    /// From a line's word.
    pub fn parse(word: &str) -> Option<CounterOf> {
        match word.trim().to_lowercase().as_str() {
            "server" => Some(CounterOf::Server),
            "all" | "everything" => Some(CounterOf::All),
            other => Someone::parse(other).map(CounterOf::Each),
        }
    }

    /// Whether it's one each player (so the scope's the same for any of them).
    pub fn per_player(self) -> bool {
        matches!(self, CounterOf::Each(_))
    }

    /// In a read-back.
    pub fn said(self) -> String {
        match self {
            CounterOf::Each(someone) => format!("{}'s", someone.said()),
            CounterOf::Server => "this server's".to_owned(),
            CounterOf::All => "one for everything".to_owned(),
        }
    }
}

impl Serialize for CounterOf {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

impl<'de> Deserialize<'de> for CounterOf {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<CounterOf, D::Error> {
        let word = String::deserialize(deserializer)?;
        CounterOf::parse(&word).ok_or_else(|| serde::de::Error::custom(format!("a counter is a player's (player, target, killer, victim), the server's or all, not `{word}`")))
    }
}

/// When a counter goes back to 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reset {
    /// Never: it counts on for good.
    #[default]
    Never,
    /// Each day, at midnight in the rule's zone.
    Daily,
    /// Each game on the server (a player's: the game on the server they're on).
    EachGame,
}

impl Reset {
    /// As a line writes it.
    pub fn word(self) -> &'static str {
        match self {
            Reset::Never => "never",
            Reset::Daily => "daily",
            Reset::EachGame => "each_game",
        }
    }

    /// From a line's word.
    pub fn parse(word: &str) -> Option<Reset> {
        match word.trim().to_lowercase().replace('-', "_").as_str() {
            "never" => Some(Reset::Never),
            "daily" | "each_day" => Some(Reset::Daily),
            "each_game" | "per_game" => Some(Reset::EachGame),
            _ => None,
        }
    }
}

/// The longest name of a counter or a mark.
pub const NAME_MOST: usize = 32;

/// A counter's or a mark's name: letters, digits and `_`, up to [`NAME_MOST`], kept in lower case.
pub fn tidy_name(what: &str, name: &str) -> Result<String, String> {
    let name = name.trim().to_lowercase();
    if name.is_empty() || name.chars().count() > NAME_MOST || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(format!("a {what}'s name is 1 to {NAME_MOST} letters, digits or _ (as kills_today), not `{name}`"));
    }
    Ok(name)
}

/// A rules' counter, as a block names it: its name, whose it is and when it goes back to 0. Every block naming one
/// counter agrees on whose and when (checked as a rule is kept, against the other rules).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Counter {
    /// Its name.
    pub name: String,
    /// Whose.
    pub of: CounterOf,
    /// When it goes back to 0.
    #[serde(default)]
    pub reset: Reset,
}

impl Counter {
    /// Itself checked and tidied.
    pub fn checked(self) -> Result<Counter, String> {
        let name = tidy_name("counter", &self.name)?;
        if self.reset == Reset::EachGame && self.of == CounterOf::All {
            return Err("a counter that goes back to 0 each game is a server's or a player's, not all's (which game?)".to_owned());
        }
        Ok(Counter { name, ..self })
    }

    /// As a line writes it: `kills_today player daily` (whose and when left out where they're the usual: the player,
    /// never).
    pub fn word(&self) -> String {
        let mut out = self.name.clone();
        out.push(' ');
        out.push_str(self.of.word());
        if self.reset != Reset::Never {
            out.push(' ');
            out.push_str(self.reset.word());
        }
        out
    }

    /// From a line's words: its name, then whose (player if none is said), then when it goes back to 0 (never if
    /// none). What's left after them is handed back.
    pub fn parse(text: &str) -> Result<(Counter, &str), String> {
        let text = text.trim_start();
        let end = text.find(char::is_whitespace).unwrap_or(text.len());
        let name = &text[..end];
        let mut rest = text[end..].trim_start();
        let mut of = CounterOf::Each(Someone::Player);
        let mut reset = Reset::Never;
        for _ in 0..2 {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..end];
            if let Some(found) = CounterOf::parse(word) {
                of = found;
            } else if let Some(found) = Reset::parse(word) {
                reset = found;
            } else {
                break;
            }
            rest = rest[end..].trim_start();
        }
        Ok((Counter { name: name.to_owned(), of, reset }.checked()?, rest))
    }

    /// In a read-back: "the counter kills_today (the player's, back to 0 each day)".
    pub fn said(&self) -> String {
        let reset = match self.reset {
            Reset::Never => "",
            Reset::Daily => ", back to 0 each day",
            Reset::EachGame => ", back to 0 each game",
        };
        format!("the counter {} ({}{reset})", self.name, self.of.said())
    }
}

/// How a step changes a counter: by a number (`+1`, `-2`), or to one (`= 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Added (a negative takes away).
    By(i64),
    /// Set.
    To(i64),
}

impl Change {
    /// The value after it.
    pub fn apply(self, value: i64) -> i64 {
        match self {
            Change::By(n) => value.saturating_add(n),
            Change::To(n) => n,
        }
    }

    /// As a line writes it: `+1`, `-2`, `= 0`.
    pub fn word(self) -> String {
        match self {
            Change::By(n) if n >= 0 => format!("+{n}"),
            Change::By(n) => n.to_string(),
            Change::To(n) => format!("= {n}"),
        }
    }

    /// From a line's word, or why not.
    pub fn parse(text: &str) -> Result<Change, String> {
        let text = text.trim();
        let wrong = || format!("a count is +N, -N or = N (as +1 or = 0), not `{text}`");
        if let Some(rest) = text.strip_prefix('=') {
            return rest.trim().parse().map(Change::To).map_err(|_| wrong());
        }
        if let Some(rest) = text.strip_prefix('+') {
            return rest.trim().parse().map(Change::By).map_err(|_| wrong());
        }
        if text.starts_with('-') {
            return text.replace(' ', "").parse().map(Change::By).map_err(|_| wrong());
        }
        Err(wrong())
    }

    /// In a read-back: "add 1 to", "take 2 from", "set to 0".
    pub fn said(self, counter: &str) -> String {
        match self {
            Change::By(n) if n >= 0 => format!("add {n} to {counter}"),
            Change::By(n) => format!("take {} from {counter}", n.unsigned_abs()),
            Change::To(n) => format!("set {counter} to {n}"),
        }
    }
}

impl Serialize for Change {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.word())
    }
}

impl<'de> Deserialize<'de> for Change {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Change, D::Error> {
        let text = String::deserialize(deserializer)?;
        Change::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// What a rule's mute silences (the console's `mute <player> voice|text|all`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Silence {
    /// Their voice.
    #[default]
    Voice,
    /// Their text chat.
    Text,
    /// Both.
    All,
}

impl Silence {
    /// As the console and a line write it.
    pub fn word(self) -> &'static str {
        match self {
            Silence::Voice => "voice",
            Silence::Text => "text",
            Silence::All => "all",
        }
    }

    /// From a line's word.
    pub fn parse(word: &str) -> Option<Silence> {
        match word.trim().to_lowercase().as_str() {
            "voice" => Some(Silence::Voice),
            "text" | "chat" => Some(Silence::Text),
            "all" | "both" => Some(Silence::All),
            _ => None,
        }
    }

    /// In a read-back.
    pub fn said(self) -> &'static str {
        match self {
            Silence::Voice => "their voice",
            Silence::Text => "their text chat",
            Silence::All => "their voice and text chat",
        }
    }
}

/// Which voice a voice key switches (the voice toggles' keys, B2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    /// Global voice (V): `voice_global`.
    Global,
    /// Team voice (B): `voice_team`.
    Team,
    /// Proximity voice (N): `voice_proximity`.
    Proximity,
    /// Voice chat as a whole: `voice`.
    All,
}

impl Voice {
    /// Every one, in the order the editors offer them.
    pub const EVERY: [Voice; 4] = [Voice::Global, Voice::Team, Voice::Proximity, Voice::All];

    /// As a line writes it.
    pub fn word(self) -> &'static str {
        match self {
            Voice::Global => "global",
            Voice::Team => "team",
            Voice::Proximity => "proximity",
            Voice::All => "all",
        }
    }

    /// From a line's word.
    pub fn parse(word: &str) -> Option<Voice> {
        match word.trim().to_lowercase().as_str() {
            "global" => Some(Voice::Global),
            "team" => Some(Voice::Team),
            "proximity" | "proxy" => Some(Voice::Proximity),
            "all" | "voice" => Some(Voice::All),
            _ => None,
        }
    }

    /// The `dedicated.toml` key it switches (as the voice toggles do).
    pub fn key(self) -> &'static str {
        match self {
            Voice::Global => "voice_global",
            Voice::Team => "voice_team",
            Voice::Proximity => "voice_proximity",
            Voice::All => "voice",
        }
    }

    /// In a read-back.
    pub fn said(self) -> &'static str {
        match self {
            Voice::Global => "global voice (V)",
            Voice::Team => "team voice (B)",
            Voice::Proximity => "proximity voice (N)",
            Voice::All => "voice chat",
        }
    }
}

/// A length of time as a line writes it (`30s`, `10m`, `2h`, `1d`), in seconds: Huragok's own words for times.
pub fn seconds_of(what: &str, text: &str) -> Result<u32, String> {
    let text = text.trim();
    let seconds = crate::time::parse_time(text).map_err(|_| format!("{what} is a time such as 30s, 10m, 2h or 1d, not `{text}`"))?;
    u32::try_from(seconds).map_err(|_| format!("{what} is too long: `{text}`"))
}

/// A length of time as a line writes it: the shortest of `90s`, `10m`, `2h`, `3d` that says it exactly.
pub fn seconds_word(seconds: u32) -> String {
    match seconds {
        s if s > 0 && s % 86_400 == 0 => format!("{}d", s / 86_400),
        s if s > 0 && s % 3600 == 0 => format!("{}h", s / 3600),
        s if s > 0 && s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whom_is_one_or_a_pair_written_with_a_plus() {
        assert_eq!(Whom::parse("player").unwrap(), Whom::one(Someone::Player));
        assert_eq!(Whom::parse(" Player+Target ").unwrap(), Whom::pair(Someone::Player, Someone::Target));
        assert_eq!(Whom::pair(Someone::Target, Someone::Player).word(), "target+player");
        assert!(Whom::parse("player+player").unwrap_err().contains("two people"));
        assert!(Whom::parse("caller").is_err());
        let json = serde_json::to_value(Whom::pair(Someone::Killer, Someone::Victim)).unwrap();
        assert_eq!(json, serde_json::json!("killer+victim"));
        assert_eq!(serde_json::from_value::<Whom>(json).unwrap(), Whom::pair(Someone::Killer, Someone::Victim));
    }

    #[test]
    fn a_span_is_open_at_either_end_and_reads_back_the_same() {
        for (text, span) in [
            ("10-", Span::at_least(10)),
            ("-5", Span::at_most(5)),
            ("3-8", Span::between(3, 8)),
            ("4", Span::between(4, 4)),
            ("--5", Span::at_most(-5)),
            ("-10--5", Span::between(-10, -5)),
            ("-3-", Span::at_least(-3)),
        ] {
            assert_eq!(Span::parse("x", text).unwrap(), span, "{text}");
            assert_eq!(Span::parse("x", &span.word()).unwrap(), span, "{text} written out");
        }
        assert!(Span::parse("visits", "lots").unwrap_err().contains("visits is a number or a range"));
        assert!(Span::parse("visits", "-").is_err());
        assert!(Span::between(8, 3).checked("kills", 0, 500).unwrap_err().contains("can't hold"));
        assert!(Span::at_least(501).checked("kills", 0, 500).unwrap_err().contains("goes from 0 to 500"));
        assert!(Span::at_least(10).holds(10) && !Span::at_least(10).holds(9) && Span::at_most(5).holds(-2));
        assert_eq!((Span::at_least(10).said(), Span::between(4, 4).said()), ("10 or more".to_owned(), "exactly 4".to_owned()));
    }

    #[test]
    fn a_counter_is_named_with_whose_and_when_it_goes_back_and_a_change_is_signed() {
        let (counter, rest) = Counter::parse("Kills_Today player daily +1").unwrap();
        assert_eq!(counter, Counter { name: "kills_today".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Daily });
        assert_eq!(rest, "+1");
        let (counter, rest) = Counter::parse("night server 10-").unwrap();
        assert_eq!((counter.of, counter.reset, rest), (CounterOf::Server, Reset::Never, "10-"));
        let (counter, _) = Counter::parse("games").unwrap();
        assert_eq!(counter.word(), "games player", "whose is always written, when only when it isn't never");
        assert!(Counter::parse("all_game all each_game").unwrap_err().contains("which game"));
        assert!(Counter::parse("kills-today").unwrap_err().contains("letters, digits or _"));
        for (text, change) in [("+1", Change::By(1)), ("-2", Change::By(-2)), ("= 0", Change::To(0)), ("=-3", Change::To(-3))] {
            assert_eq!(Change::parse(text).unwrap(), change);
            assert_eq!(Change::parse(&change.word()).unwrap(), change);
        }
        assert!(Change::parse("1").is_err());
        assert_eq!(Change::By(i64::MAX).apply(5), i64::MAX, "never wraps around");
        assert_eq!(serde_json::to_value(Change::To(0)).unwrap(), serde_json::json!("= 0"));
    }

    #[test]
    fn times_are_written_the_shortest_way_that_says_them_exactly() {
        assert_eq!((seconds_word(600), seconds_word(7200), seconds_word(86_400), seconds_word(90)), ("10m".into(), "2h".into(), "1d".into(), "90s".into()));
        assert_eq!(seconds_of("a mute", "10m").unwrap(), 600);
        assert!(seconds_of("a mute", "soon").unwrap_err().contains("a mute is a time"));
        assert_eq!(Voice::parse("proxy"), Some(Voice::Proximity));
        assert_eq!(Silence::parse("chat"), Some(Silence::Text));
    }
}
