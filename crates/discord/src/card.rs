//! A card: one thing that happened, as Discord shows it (the Python version's `cards.Card` and `cards.embed`).
//!
//! - Its **kind** (`alerts-crashed`) names its line in the message kinds: where it goes, its colour, its ping.
//! - **Each post shows its part (D2)**: the embed's author line is the part's face and name (the Superintendent for
//!   the servers, Vergil for moderation, Huragok for the program and setup), in place of the Python version's three
//!   webhooks under three names. The lore stays; the fragile second author goes.
//! - **It says how far it reaches** (decided 21 November 2026): "Every server" for a mute, kick or ban, the
//!   server's name for what happened on it, nothing for what's the player's (a strike).
//! - **It fits Discord's limits** (6,000 characters a card, 4,096 a description, 25 fields of 1,024): the line goes
//!   first, and what's after it gets what's left.

use serde_json::{Value, json};

use crate::settings::Settings;

/// Discord refuses a card over 6,000 characters in all: kept under.
pub const MOST_CARD: usize = 5900;
/// A footer's room.
pub const MOST_FOOTER: usize = 1000;
/// A description's room.
pub const MOST_DESCRIPTION: usize = 3800;
/// A field's room.
pub const MOST_FIELD: usize = 1000;

/// Whose doing it is: which log a finished ticket goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// Vergil's and the Superintendent's: `huragok-logs`.
    Huragok,
    /// A person's (a moderator's action, a call for an admin): `logs`.
    People,
}

impl Owner {
    /// Its word, as `tickets.owner` keeps it.
    pub const fn word(self) -> &'static str {
        match self {
            Owner::Huragok => "huragok",
            Owner::People => "people",
        }
    }

    /// From what's kept.
    pub fn parse(word: &str) -> Owner {
        if word == "people" { Owner::People } else { Owner::Huragok }
    }
}

/// How far what a card is about reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Reach {
    /// What happened on its server: the server's name is shown.
    #[default]
    There,
    /// Every server (a mute, kick or ban; the word lists).
    Every,
    /// Its server alone.
    Only,
    /// The player's, no server's (a strike).
    Player,
}

impl Reach {
    /// Its word, as a card's JSON keeps it.
    pub const fn word(self) -> &'static str {
        match self {
            Reach::There => "",
            Reach::Every => "every",
            Reach::Only => "only",
            Reach::Player => "players",
        }
    }

    /// From what's kept.
    pub fn parse(word: &str) -> Reach {
        match word {
            "every" => Reach::Every,
            "only" => Reach::Only,
            "players" => Reach::Player,
            _ => Reach::There,
        }
    }
}

/// One thing that happened.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Its kind: `feed-kind`, its line among the message kinds.
    pub kind: String,
    /// What happened, in one line: the compact style, and the card's own text.
    pub line: String,
    /// Its title.
    pub heading: String,
    /// Its fields: (name, value).
    pub fields: Vec<(String, String)>,
    /// Its footer, after how far it reaches.
    pub footer: String,
    /// The server it's about, by name, for showing; and by id.
    pub server: Option<(i64, String)>,
    /// Who did it, as `feed.moderation.sources` names it.
    pub source: String,
    /// A burst of these becomes one.
    pub merge: bool,
    /// Sent before the rest.
    pub urgent: bool,
    /// A colour of its own, over its line's.
    pub colour: Option<String>,
    /// The player it's about (their ID), whom its buttons act on.
    pub subject: String,
    /// Their name, as it was.
    pub subject_name: String,
    /// Whose doing.
    pub owner: Owner,
    /// A person did this: it's on the record, not for anyone to answer.
    pub decided: bool,
    /// The one incident it's part of: a ticket for it is added to, never a second one.
    pub problem: String,
    /// The word rule a strike was on, for clearing it from its card.
    pub rule: String,
    /// How far it reaches.
    pub reach: Reach,
    /// The ledger's case it's about: its record is what came before it.
    pub case: i64,
    /// The part that speaks for it (D2).
    pub part: lore::Part,
    /// The face it wears.
    pub face: lore::Face,
    /// Files posted with it (D21: a game's kill feed and film).
    pub files: Vec<crate::rest::File>,
    /// Kept as this `discord_posts` key once posted (its channel and message, never an attachment's address).
    pub keep_as: String,
}

impl Card {
    /// A card of a kind, said by a part.
    pub fn new(kind: &str, line: String, heading: String, part: lore::Part) -> Card {
        Card {
            kind: kind.to_owned(),
            line,
            heading,
            fields: Vec::new(),
            footer: String::new(),
            server: None,
            source: String::new(),
            merge: false,
            urgent: false,
            colour: None,
            subject: String::new(),
            subject_name: String::new(),
            owner: Owner::Huragok,
            decided: false,
            problem: String::new(),
            rule: String::new(),
            reach: Reach::There,
            case: 0,
            part,
            face: face_of(kind),
            files: Vec::new(),
            keep_as: String::new(),
        }
    }

    /// On a server.
    pub fn on(mut self, server: i64, name: &str) -> Card {
        self.server = Some((server, name.to_owned()));
        self
    }

    /// About a player.
    pub fn about(mut self, id: &str, name: &str) -> Card {
        self.subject = id.to_lowercase();
        self.subject_name = name.to_owned();
        self
    }

    /// Its feed: the first part of its kind (`alerts` of `alerts-crashed`).
    pub fn feed(&self) -> &str {
        self.kind.split('-').next().unwrap_or("")
    }

    /// The server's name, if it's on one.
    pub fn server_name(&self) -> &str {
        self.server.as_ref().map_or("", |(_, n)| n.as_str())
    }

    /// How far it reaches, as its footer and its compact line start with it.
    pub fn reach_words(&self) -> String {
        match (self.reach, self.server_name()) {
            (Reach::Every, _) => "Every server".to_owned(),
            (Reach::Player, _) | (_, "") => String::new(),
            (Reach::Only, name) => format!("{} only", crate::clean::clean(name)),
            (Reach::There, name) => crate::clean::clean(name),
        }
    }

    /// As one line (a log channel's, `compact`).
    pub fn compact(&self) -> String {
        let reach = self.reach_words();
        let mut out = if reach.is_empty() { self.line.clone() } else { format!("{reach} · {}", self.line) };
        if !self.footer.is_empty() {
            out.push_str(" · ");
            out.push_str(&self.footer);
        }
        out
    }

    /// What's kept of it with a ticket (`tickets.card`).
    pub fn kept(&self) -> Value {
        json!({
            "kind": self.kind, "line": self.line, "heading": self.heading, "fields": self.fields, "footer": self.footer,
            "server": self.server.as_ref().map(|(_, n)| n.clone()), "source": self.source, "colour": self.colour, "rule": self.rule,
            "reach": self.reach.word(), "case": self.case, "face": self.face.glyph(),
        })
    }
}

/// The face a kind of card wears: the Superintendent's, as on New Mombasa's screens.
pub fn face_of(kind: &str) -> lore::Face {
    use lore::Face;
    match kind {
        "alerts-crashed" | "alerts-faulted" | "alerts-start-failed" | "alerts-hung" | "alerts-restart-loop" | "alerts-update-failed"
        | "alerts-update-put-back" => Face::Sad,
        "alerts-slow" | "alerts-watchdog-restart" | "alerts-rcon-sign-in" | "vergil-heard" | "vergil-name-asked" | "findings-call"
        | "findings-accusation" | "findings-kick-votes" | "findings-kill-rate" => Face::Confused,
        "findings-kill-burst" => Face::Happy,
        "alerts-recovered" | "servers-started" | "servers-adopted" | "servers-restarted" | "alerts-huragok-started" => Face::Happy,
        "servers-stopped" => Face::Sleeping,
        "moderation-ban" | "moderation-kick" | "vergil-strike" | "vergil-name-kick" | "watch-anti-cheat" | "findings-anti-cheat" => Face::Angry,
        "audit-setup" | "audit-settings" | "audit-notes" | "audit-link" | "audit-power" => Face::Bored,
        _ => Face::Neutral,
    }
}

/// The part that speaks for a feed (the Python version's personas).
pub fn part_of(feed: &str) -> lore::Part {
    match feed {
        "alerts" | "servers" | "games" | "joins" | "seeding" | "notify" => lore::Part::Superintendent,
        "content" | "audit" => lore::Part::Huragok,
        _ => lore::Part::Vergil,
    }
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// The embed's author line: the part's face and name (D2), its picture if the host gave one.
pub fn author(settings: &Settings, part: lore::Part, face: lore::Face) -> Option<Value> {
    let persona = part.persona();
    let key = persona.name.to_lowercase();
    if !settings.get("personas.enabled").as_bool().unwrap_or(true) {
        return None;
    }
    let own = settings.text(&format!("personas.{key}.name"));
    let name = if own.is_empty() { persona.name.to_owned() } else { own };
    let mut author = json!({"name": cut(&format!("{} {}", face.glyph(), name), 250)});
    let picture = settings.text(&format!("personas.{key}.picture"));
    if picture.starts_with("https://") {
        author["icon_url"] = json!(picture);
    }
    Some(author)
}

/// A card, as Discord's embed: its colour given.
pub fn embed(settings: &Settings, card: &Card, colour: u32) -> Value {
    let footer: String = cut(&[card.reach_words(), card.footer.clone()].iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" · "), MOST_FOOTER);
    let heading = cut(&card.heading, 240);
    let author_name = author(settings, card.part, card.face);
    let author_len = author_name.as_ref().and_then(|a| a.get("name")).and_then(Value::as_str).map_or(0, |n| n.chars().count());
    let mut room = MOST_CARD.saturating_sub(heading.chars().count() + footer.chars().count() + author_len);
    let line = cut(&card.line, MOST_DESCRIPTION.min(room));
    room = room.saturating_sub(line.chars().count());
    let mut form = json!({"description": if line.is_empty() { "-".to_owned() } else { line }, "color": colour});
    if !heading.is_empty() {
        form["title"] = json!(heading);
    }
    if let Some(author) = author_name {
        form["author"] = author;
    }
    let mut fields = Vec::new();
    for (name, value) in card.fields.iter().take(10) {
        let name = cut(name, 240);
        let value = cut(if value.is_empty() { "-" } else { value }, MOST_FIELD);
        let needed = name.chars().count();
        if room <= needed || name.is_empty() {
            break;
        }
        let value = cut(&value, room - needed);
        if value.is_empty() {
            break;
        }
        room -= needed + value.chars().count();
        fields.push(json!({"name": name, "value": value, "inline": false}));
    }
    if !fields.is_empty() {
        form["fields"] = Value::Array(fields);
    }
    if !footer.is_empty() {
        form["footer"] = json!({"text": footer});
    }
    form
}

/// A burst, as one card: the lines of all of them.
pub fn merged(cards: &[Card]) -> Card {
    let first = cards[0].clone();
    let shown: Vec<&str> = cards.iter().take(30).map(|c| c.line.as_str()).collect();
    let mut text = shown.join("\n");
    if cards.len() > shown.len() {
        text.push_str(&format!("\n…and {} more", cards.len() - shown.len()));
    }
    let same = cards.iter().all(|c| c.reach == first.reach && c.server == first.server);
    Card { line: text, reach: if same { first.reach } else { Reach::There }, server: if same { first.server.clone() } else { None }, ..first }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_post_shows_its_part_in_the_author_line_with_its_face() {
        let settings = Settings::default();
        let card = Card::new("alerts-crashed", "It stopped".into(), "Crashed".into(), lore::Part::Superintendent);
        let form = embed(&settings, &card, 0xE74C3C);
        assert_eq!(form["author"]["name"], "[;_;] Superintendent");
        assert_eq!(form["color"], 0xE74C3C);
        let renamed = Settings::read(&[("personas.vergil.name".into(), "\"VERGIL\"".into())], &[]);
        let card = Card::new("moderation-kick", "x".into(), "Kick".into(), lore::Part::Vergil);
        assert_eq!(embed(&renamed, &card, 0)["author"]["name"], "[>_<] VERGIL");
    }

    #[test]
    fn a_card_never_goes_over_discords_six_thousand_characters() {
        let settings = Settings::default();
        let mut card = Card::new("moderation-mute", "x".repeat(5000), "h".repeat(300), lore::Part::Vergil);
        card.fields = (0..12).map(|n| (format!("field {n}"), "v".repeat(1200))).collect();
        card.footer = "f".repeat(1200);
        let form = embed(&settings, &card, 0);
        let total: usize = ["title", "description"].iter().map(|k| form[k].as_str().map_or(0, |s| s.chars().count())).sum::<usize>()
            + form["footer"]["text"].as_str().map_or(0, |s| s.chars().count())
            + form["author"]["name"].as_str().map_or(0, |s| s.chars().count())
            + form["fields"].as_array().map_or(0, |f| f.iter().map(|f| f["name"].as_str().unwrap().len() + f["value"].as_str().unwrap().len()).sum());
        assert!(total <= 6000, "{total}");
        assert!(form["fields"].as_array().is_none_or(|f| f.len() <= 25));
    }

    #[test]
    fn a_card_says_how_far_it_reaches() {
        let mut card = Card::new("moderation-ban", "x".into(), String::new(), lore::Part::Vergil).on(1, "Alpha");
        card.reach = Reach::Every;
        assert_eq!(card.compact(), "Every server · x");
        card.reach = Reach::Only;
        assert_eq!(card.compact(), "Alpha only · x");
        card.reach = Reach::Player;
        assert_eq!(card.compact(), "x");
    }
}
