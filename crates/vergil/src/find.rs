//! Who a command means (the Python version's `targets.py`). Every command that names a player finds them here, so
//! every one has the same guards. Names can't be trusted to pick a player: they're free text, several players share
//! one (30 "Player"s one night), they have spaces, capitals and apostrophes, and they change at will. What a command
//! acts on is a player ID, so:
//!
//! - **The player is the longest name the line starts with** ("!kick Nate Hill spam"), word for word in any case;
//!   quotes work too. A name that is the start of a longer one, with more words after it, could be either: the caller
//!   is asked, unless the next word is one the command expects there (a time, a rule): [`split`].
//! - **A name more than one player has acts on nobody**: the caller gets each, one a line, with what to type: `#4` for
//!   someone on their server, `@1` for someone who isn't (the caller's own list, ten minutes).
//! - **Names that only look alike** (`ΒRAVO`, a Greek Β, beside Bravo) are offered, never acted on; so is **a name a
//!   typo or two away** (`brovo` for Bravo: [`crate::search::near`], the ONI RCON package's P11).
//! - **A bare number that is also someone's name** is asked about (a troll's name, to have the wrong player hit).
//! - **The start of a name acts on nobody**, except for a command that only lifts (`start`), and then only when one
//!   player on has it.
//!
//! Who's on comes from every server's roster; who's been seen from the database ([`Seen`]). Pure: the caller hands
//! both in.

use crate::tag::{is_id_start, is_player_id};
use crate::text::{looks, plain};

/// How far a command reaches for its player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// On the caller's server now.
    Here,
    /// On any server now; by player ID or @number, someone who left too.
    Any,
    /// Anyone seen: on a server or not.
    Seen,
}

/// Someone on a server now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnServer {
    /// The server's id.
    pub server: i64,
    /// The server's name.
    pub server_name: String,
    /// Their #number there.
    pub number: u32,
    /// Their player ID (lower case).
    pub id: String,
    /// Their name there (empty until 0.10 names them).
    pub name: String,
}

/// Someone Huragok has seen: a `players` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenPlayer {
    /// Their player ID.
    pub id: String,
    /// The name they were last seen under.
    pub name: String,
    /// When, seconds since 1970.
    pub last_seen: i64,
}

/// Who's been seen, by name or ID: the database, at the edge.
pub trait Seen {
    /// Everyone seen under a name that is `plain` ([`crate::text::plain`]), with that name as they wrote it.
    fn named(&self, plain: &str) -> Vec<SeenPlayer>;
    /// Every name seen that starts with this word (plain), for the longest name a line starts with.
    fn names_starting(&self, word: &str) -> Vec<String>;
    /// Someone by their whole player ID.
    fn by_id(&self, id: &str) -> Option<SeenPlayer>;
    /// Everyone whose player ID starts with this.
    fn id_starting(&self, start: &str) -> Vec<SeenPlayer>;
}

/// Nobody seen: for a test, or a caller with no records.
pub struct NoneSeen;

impl Seen for NoneSeen {
    fn named(&self, _: &str) -> Vec<SeenPlayer> {
        Vec::new()
    }
    fn names_starting(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn by_id(&self, _: &str) -> Option<SeenPlayer> {
        None
    }
    fn id_starting(&self, _: &str) -> Vec<SeenPlayer> {
        Vec::new()
    }
}

/// Someone a command could mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Their player ID.
    pub id: String,
    /// Their name.
    pub name: String,
    /// The server they're on now, with their #number there.
    pub on: Option<(i64, String, u32)>,
    /// When they were last seen, for someone who isn't on.
    pub last_seen: Option<i64>,
}

impl Candidate {
    fn on(player: &OnServer) -> Candidate {
        Candidate {
            id: player.id.clone(),
            name: player.name.clone(),
            on: Some((player.server, player.server_name.clone(), player.number)),
            last_seen: None,
        }
    }

    fn seen(record: &SeenPlayer, on: Option<&OnServer>) -> Candidate {
        Candidate {
            id: record.id.clone(),
            name: on.map_or_else(|| record.name.clone(), |p| if p.name.is_empty() { record.name.clone() } else { p.name.clone() }),
            on: on.map(|p| (p.server, p.server_name.clone(), p.number)),
            last_seen: Some(record.last_seen),
        }
    }

    /// Whether they're on the caller's server.
    pub fn here(&self, here: Option<i64>) -> bool {
        here.is_some() && self.on.as_ref().map(|(server, _, _)| *server) == here
    }
}

/// What a finder said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// That one player, and how they were picked (`#4`, `@2`, or empty for a name or an ID).
    One(Candidate, String),
    /// Several could be meant: the caller picks. `about` is what was typed; `alike` says nobody has the name itself.
    Ask {
        /// What was typed, quoted.
        about: String,
        /// Who it could be.
        found: Vec<Candidate>,
        /// Nobody has the name itself: these only look like it.
        alike: bool,
    },
    /// Nobody, and why, in the caller's words.
    Nobody(String),
}

/// The players a finder reads.
pub struct Roster<'a> {
    /// The caller's server; `None` for someone not in a game (a command on the local connection, the GUI, Discord).
    pub here: Option<i64>,
    /// Everyone on every server now.
    pub on: &'a [OnServer],
    /// Who's been seen.
    pub seen: &'a dyn Seen,
    /// The caller's @numbers: their last lists' entries.
    pub picks: &'a [Candidate],
    /// The commands' prefix, for what a reply suggests.
    pub prefix: &'a str,
}

impl Roster<'_> {
    fn here_players(&self) -> Vec<&OnServer> {
        let mut found: Vec<&OnServer> = match self.here {
            Some(server) => self.on.iter().filter(|p| p.server == server).collect(),
            None => self.on.iter().collect(),
        };
        found.sort_by_key(|p| (p.server, p.number));
        found
    }

    fn on_anywhere(&self, id: &str) -> Option<&OnServer> {
        let mut on: Vec<&OnServer> = self.on.iter().filter(|p| p.id == id).collect();
        on.sort_by_key(|p| Some(p.server) != self.here);
        on.into_iter().next()
    }

    fn not_here(&self, candidate: &Candidate, who: &str, scope: Scope) -> String {
        if let Some((_, server, _)) = &candidate.on {
            format!("{who} is on {server}, not this server.")
        } else if scope == Scope::Any {
            format!("{who} isn't on any server now: their ID or @number names them anyway.")
        } else {
            format!("{who} isn't on this server now.")
        }
    }
}

/// The quotes a name can be written in, as the console takes them: "Master Chief".
fn closing(open: char) -> Option<char> {
    match open {
        '"' => Some('"'),
        '\u{201C}' => Some('\u{201D}'),
        '\'' => Some('\''),
        _ => None,
    }
}

/// What [`split`] read off a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Split {
    /// The name (or #number, @number, ID) the line starts with, and the words after it.
    Named(String, Vec<String>),
    /// The name could be a shorter one or a longer one: the caller is asked.
    Ask {
        /// What was typed, quoted.
        about: String,
        /// Who it could be.
        found: Vec<Candidate>,
    },
}

/// Who a line names, and the words after them: "Nate Hill spam" is ("Nate Hill", ["spam"]). The longest name it
/// starts with, word for word in any case: a player's on (the caller's server, or every server for someone not in a
/// game), or a name of more than one word seen. Otherwise the first word (a #number, @number, ID, a one-word name, or
/// one nobody has: [`find`] says why). A name in quotes is taken as written.
///
/// When the name found is the start of a longer one (Nate, with Nate Hill on too) and words follow, the line can't
/// say which: "!kick nate higgins spam" would kick Nate for a typo. The caller is asked, unless the word after the
/// shorter name is one the command expects there (`follows`): "!mute nate 10m".
pub fn split(text: &str, roster: &Roster<'_>, follows: &dyn Fn(&str) -> bool) -> Split {
    let text = text.trim();
    if let Some(open) = text.chars().next()
        && let Some(close) = closing(open)
    {
        let body = &text[open.len_utf8()..];
        // The quote that ends the name ends a word too: the one in "it's" doesn't
        let mut end = None;
        for (i, c) in body.char_indices() {
            let after = &body[i + c.len_utf8()..];
            if c == close && (after.is_empty() || after.starts_with(' ')) {
                end = Some((i, after));
                break;
            }
        }
        if let Some((i, after)) = end
            && i > 0
        {
            let rest = after.split_whitespace().map(str::to_owned).collect();
            return Split::Named(body[..i].trim().to_owned(), rest);
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some(first) = words.first() else { return Split::Named(String::new(), Vec::new()) };
    let folded: Vec<String> = words.iter().map(|w| plain(w)).collect();
    let here = roster.here_players();
    let on_names: Vec<&str> = here.iter().map(|p| p.name.as_str()).filter(|n| !n.is_empty()).collect();
    let seen: Vec<String> = if words.len() > 1 {
        roster.seen.names_starting(&plain(first)).into_iter().filter(|n| !on_names.contains(&n.as_str())).collect()
    } else {
        Vec::new()
    };
    let mut all: Vec<&str> = on_names.iter().copied().chain(seen.iter().map(String::as_str)).collect();
    all.sort_unstable();
    all.dedup();
    let starts = |name: &str, count: usize| {
        let parts: Vec<String> = name.split_whitespace().map(plain).collect();
        parts.len() >= count && parts[..count] == folded[..count]
    };
    let mut best = (*first).to_owned();
    let mut longest = 0;
    for name in &all {
        let count = name.split_whitespace().count();
        if longest < count && count <= words.len() && starts(name, count) {
            best = (*name).to_owned();
            longest = count;
        }
    }
    let matched = longest > 1 || all.iter().any(|n| n.split_whitespace().count() == 1 && starts(n, 1));
    let longest = longest.max(1);
    let longer: Vec<&str> =
        all.iter().copied().filter(|n| n.split_whitespace().count() > longest && starts(n, longest)).collect();
    if matched && !longer.is_empty() && words.len() > longest && !follows(words[longest]) {
        let mut found = Vec::new();
        for name in std::iter::once(best.as_str()).chain(longer.iter().copied()) {
            let on: Vec<Candidate> = here.iter().filter(|p| p.name == name).map(|p| Candidate::on(p)).collect();
            if on.is_empty() {
                found.extend(roster.seen.named(&plain(name)).iter().map(|r| Candidate::seen(r, roster.on_anywhere(&r.id))));
            } else {
                found.extend(on);
            }
        }
        return Split::Ask { about: format!("'{}…'", words[..=longest].join(" ")), found };
    }
    Split::Named(best, words[longest..].iter().map(|w| (*w).to_owned()).collect())
}

/// The one player `reference` means, for a command reaching as far as `scope`. In order: `@1` (the caller's last
/// list), `#number` (or the number alone), a player ID, a name, the first 8 or more characters of a player ID; the start
/// of a name only with `start`, and only when one player on has it. `tag` writes a player for a reply.
pub fn find(reference: &str, roster: &Roster<'_>, scope: Scope, start: bool, tag: &dyn Fn(&Candidate) -> String) -> Found {
    let mut reference = reference.trim();
    if let Some(open) = reference.chars().next()
        && let Some(close) = closing(open)
        && reference.chars().count() > 1
        && reference.ends_with(close)
    {
        reference = reference[open.len_utf8()..reference.len() - close.len_utf8()].trim();
    }
    if reference.is_empty() {
        return Found::Nobody(format!(
            "Name a player: their #number from {}players, their name or player ID.",
            roster.prefix
        ));
    }
    let here = roster.here_players();
    let away = |candidate: Candidate, explicit: bool, picked: String| -> Found {
        if candidate.here(roster.here) || roster.here.is_none() && candidate.on.is_some() {
            return Found::One(candidate, picked);
        }
        let reaches = match scope {
            Scope::Seen => true,
            Scope::Any => candidate.on.is_some() || explicit,
            Scope::Here => false,
        };
        if reaches {
            Found::One(candidate, picked)
        } else {
            let who = tag(&candidate);
            Found::Nobody(roster.not_here(&candidate, &who, scope))
        }
    };
    // @1: an entry of the caller's last list
    if let Some(number) = reference.strip_prefix('@').filter(|n| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())) {
        let number: usize = number.parse().unwrap_or(0);
        if roster.picks.is_empty() {
            return Found::Nobody(format!("You have no @{number}: @numbers are the players a list or a reply named to you."));
        }
        let Some(entry) = roster.picks.get(number.wrapping_sub(1)) else {
            return Found::Nobody(format!("You have @1 to @{}.", roster.picks.len()));
        };
        let mut candidate = entry.clone();
        if let Some(on) = roster.on_anywhere(&candidate.id) {
            candidate.on = Some((on.server, on.server_name.clone(), on.number));
        } else {
            candidate.on = None;
        }
        return away(candidate, true, format!("@{number}"));
    }
    // #4, or 4 alone: their number on the caller's server
    let digits = reference.strip_prefix('#').unwrap_or(reference);
    let number = (!digits.is_empty() && digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse::<u32>().unwrap_or(0));
    if let Some(number) = number {
        let player = roster.here.and_then(|server| here.iter().find(|p| p.server == server && p.number == number));
        let named: Vec<&&OnServer> = here
            .iter()
            .filter(|p| !reference.starts_with('#') && plain(&p.name) == plain(reference) && Some(**p) != player.copied())
            .collect();
        if let Some(player) = player {
            if !named.is_empty() {
                // Someone called "4" beside #4: a troll's name, to have the wrong player hit (audit 2026-11, 5.9)
                let found = std::iter::once(Candidate::on(player)).chain(named.iter().map(|p| Candidate::on(p))).collect();
                return Found::Ask { about: format!("'{reference}'"), found, alike: false };
            }
            return Found::One(Candidate::on(player), format!("#{number}"));
        }
        if reference.starts_with('#') {
            return Found::Nobody(if roster.here.is_some() {
                format!("Nobody is #{number} on this server now. {}players lists them.", roster.prefix)
            } else {
                format!("#{number} names someone on the server it's typed on: name the player, or their ID.")
            });
        }
        // The number alone could still be someone's name
    }
    // A whole player ID
    if is_player_id(reference) {
        let id = reference.to_lowercase();
        if let Some(on) = roster.on_anywhere(&id) {
            return away(Candidate::on(on), true, String::new());
        }
        let candidate = roster.seen.by_id(&id).map_or_else(
            || Candidate { id: id.clone(), name: String::new(), on: None, last_seen: None },
            |record| Candidate::seen(&record, None),
        );
        return away(candidate, true, String::new());
    }
    // A name
    let folded = plain(reference);
    let shape = looks(reference);
    let named_here: Vec<Candidate> = here.iter().filter(|p| plain(&p.name) == folded).map(|p| Candidate::on(p)).collect();
    let lookalikes: Vec<Candidate> = here
        .iter()
        .filter(|p| !p.name.is_empty() && looks(&p.name) == shape && plain(&p.name) != folded)
        .map(|p| Candidate::on(p))
        .collect();
    if !named_here.is_empty() && !lookalikes.is_empty() {
        let found = named_here.into_iter().chain(lookalikes).collect();
        return Found::Ask { about: format!("'{reference}'"), found, alike: false };
    }
    let mut elsewhere: Vec<Candidate> = roster
        .seen
        .named(&folded)
        .iter()
        .filter(|record| !named_here.iter().any(|c| c.id == record.id))
        .map(|record| Candidate::seen(record, roster.on_anywhere(&record.id)))
        .collect();
    // Someone on another server by that name, not yet in the records
    for player in roster.on.iter().filter(|p| plain(&p.name) == folded) {
        if !named_here.iter().chain(elsewhere.iter()).any(|c| c.id == player.id) {
            elsewhere.push(Candidate::on(player));
        }
    }
    if matches!(scope, Scope::Here | Scope::Any) && !named_here.is_empty() {
        elsewhere.clear(); // someone on has it: someone gone can't be acted on here anyway
    }
    if scope == Scope::Any {
        let on: Vec<Candidate> = elsewhere.iter().filter(|c| c.on.is_some()).cloned().collect();
        elsewhere = if on.is_empty() { elsewhere.into_iter().take(1).collect() } else { on };
    }
    let found: Vec<Candidate> = named_here.into_iter().chain(elsewhere).collect();
    match found.len() {
        1 => return away(found.into_iter().next().unwrap_or_else(|| unreachable!()), false, String::new()),
        0 => {}
        _ => return Found::Ask { about: format!("'{reference}'"), found, alike: false },
    }
    // The start of a player ID, as every tag shows (8 characters or more)
    if is_id_start(reference) {
        let start = reference.to_lowercase();
        let on: Vec<&OnServer> = roster.on.iter().filter(|p| p.id.starts_with(&start)).collect();
        if on.len() == 1 {
            return away(Candidate::on(on[0]), true, String::new());
        }
        let records: Vec<SeenPlayer> = roster.seen.id_starting(&start);
        if on.is_empty() && records.len() == 1 {
            let candidate = Candidate::seen(&records[0], roster.on_anywhere(&records[0].id));
            return away(candidate, true, String::new());
        }
        if !on.is_empty() || !records.is_empty() {
            let mut found: Vec<Candidate> = on.iter().map(|p| Candidate::on(p)).collect();
            for record in &records {
                if !found.iter().any(|c| c.id == record.id) {
                    found.push(Candidate::seen(record, roster.on_anywhere(&record.id)));
                }
            }
            return Found::Ask { about: format!("'{reference}'"), found, alike: false };
        }
    }
    // Letters of another script or style: never acted on, always asked
    if !lookalikes.is_empty() {
        return Found::Ask { about: format!("'{reference}'"), found: lookalikes, alike: true };
    }
    let mut starts: Vec<&&OnServer> = here.iter().filter(|p| !p.name.is_empty() && plain(&p.name).starts_with(&folded)).collect();
    if start && starts.len() == 1 {
        return Found::One(Candidate::on(starts[0]), String::new());
    }
    for player in &here {
        if !starts.iter().any(|p| p.id == player.id)
            && shape.chars().count() >= 3
            && !player.name.is_empty()
            && looks(&player.name).starts_with(&shape)
        {
            starts.push(player);
        }
    }
    // A name a typo or two away (P11): offered, never acted on
    for player in &here {
        if !starts.iter().any(|p| p.id == player.id) && crate::search::near(&folded, &plain(&player.name)).is_some() {
            starts.push(player);
        }
    }
    if !starts.is_empty() {
        let listed: Vec<String> = starts.iter().take(LISTED).map(|p| tag(&Candidate::on(p))).collect();
        let hint = if starts.len() == 1 { format!("#{}", starts[0].number) } else { "the #number".to_owned() };
        let head = format!(
            "Nobody here is called '{reference}'. Did you mean {}? Use {hint}:",
            if listed.len() == 1 { "this" } else { "one of these" }
        );
        return Found::Nobody(std::iter::once(head).chain(listed).collect::<Vec<_>>().join("\n"));
    }
    if let Some(number) = number {
        return Found::Nobody(format!("Nobody is #{number} on this server now. {}players lists them.", roster.prefix));
    }
    Found::Nobody(format!("Nobody called '{reference}' is on or has been seen. Use their #number or player ID."))
}

/// Players named in one "could be" answer.
pub const LISTED: usize = 6;
