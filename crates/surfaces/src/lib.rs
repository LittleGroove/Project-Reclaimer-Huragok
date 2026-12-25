// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! What Huragok reads of Project Reclaimer, and how sure it is of it: the surface guards (D31, the ONI RCON
//! package's D27; `design/surface-guards.md`).
//!
//! Every reader of a Reclaimer surface (`dedicated.toml`, RCON replies and events, `server.log`, the program's
//! output, `status.json`, `supervision.json`) is a [`Reader`]: an id, a name the host reads, and the Project
//! Reclaimer versions it was verified against on a real server. Each reader says what it met that it doesn't know as
//! an [`Unexpected`] (a field, a kind, a shape, something it couldn't read at all), and a [`Guard`] keeps, for one
//! server, its version and what each reader met. A reader is **unverified** ([`Verdict`]) when the server runs a
//! version newer than the reader was verified against, or once it has met something unexpected. Unverified never
//! means a guess and never a crash: the reader carries on with what it can read, the display says it's unverified,
//! and the warnings say "Huragok's <reader> needs an update for Project Reclaimer x.y.z" naming what it met
//! (`warnings::checks::readers`).
//!
//! ```text
//!   reader (pure)  ──► Vec<Unexpected> ──► Guard::saw(reader, what)  ──► new? warning raised
//!   server's version ─────────────────────► Guard::set_version(v)     ──► newer than a reader? one line for all
//!                                            Guard::verdict(reader)    ──► the display's "unverified"
//! ```
//!
//! Nothing here reads a file or the network: the readers are in their own crates, each with its own `READER`.

#![warn(missing_docs)]

use std::fmt;

mod version;

pub use version::Version;

/// How many unexpected things one reader keeps on one server: the first few say enough, and nothing grows forever
/// (X5).
pub const KEPT: usize = 8;
/// The longest name kept of something unexpected (a field, a kind): longer is cut, so a server can't fill the log.
pub const LONGEST: usize = 60;

/// One reader of a Project Reclaimer surface, as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reader {
    /// Its id, stable: a warning's key (`status.json`).
    pub id: &'static str,
    /// As the host reads it, after "Huragok's": `status.json reader`.
    pub name: &'static str,
    /// What it reads, in a few words, for the design note and `huragok check`.
    pub reads: &'static str,
    /// The Project Reclaimer versions it was verified against on a real server, oldest first. Never empty.
    pub verified: &'static [Version],
}

impl Reader {
    /// The newest version it was verified against.
    pub fn newest(&self) -> Version {
        self.verified.iter().copied().max().unwrap_or(Version::new(0, 0, 0))
    }

    /// Whether it's verified for a server on `version`: that version or an older one (each reader keeps reading the
    /// older forms it knows; only a newer program can say something it hasn't met).
    pub fn covers(&self, version: Version) -> bool {
        version <= self.newest()
    }
}

/// Something a reader met that it doesn't know.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unexpected {
    /// A field it doesn't know, and where: `status.json`'s `foo`, `the status reply`'s `bar`.
    Field {
        /// Where (`status.json`, `players in the players reply`, `a join event`).
        place: String,
        /// The field.
        field: String,
    },
    /// A kind it doesn't know: an event, a message type, a phase word.
    Kind {
        /// What sort of thing (`event`, `message`, `phase word in status.json's state`).
        what: String,
        /// Its name, as the server said it.
        kind: String,
    },
    /// Something it knows, in a form it can't read: a value of another type, a line of a known kind in other words.
    Shape {
        /// What, in a few words (`status.json's players isn't a list`).
        what: String,
    },
    /// Something it couldn't read at all, again and again (once can be a file caught mid-write).
    Unreadable {
        /// What (`supervision.json`).
        what: String,
        /// Why, in a few words.
        why: String,
    },
}

/// A name from the server, cut to [`LONGEST`] characters and kept to one line.
fn cut(text: &str) -> String {
    let one_line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut chars = one_line.trim().chars();
    let kept: String = chars.by_ref().take(LONGEST).collect();
    if chars.next().is_some() { format!("{kept}…") } else { kept }
}

impl Unexpected {
    /// A field it doesn't know.
    pub fn field(place: &str, field: &str) -> Unexpected {
        Unexpected::Field { place: place.to_string(), field: cut(field) }
    }

    /// A kind it doesn't know.
    pub fn kind(what: &str, kind: &str) -> Unexpected {
        Unexpected::Kind { what: what.to_string(), kind: cut(kind) }
    }

    /// A known thing in a form it can't read.
    pub fn shape(what: impl Into<String>) -> Unexpected {
        Unexpected::Shape { what: what.into() }
    }

    /// Something it couldn't read at all.
    pub fn unreadable(what: &str, why: &str) -> Unexpected {
        Unexpected::Unreadable { what: what.to_string(), why: cut(why) }
    }
}

impl fmt::Display for Unexpected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unexpected::Field { place, field } => write!(f, "a field it doesn't know ({field} in {place})"),
            Unexpected::Kind { what, kind } => write!(f, "{} it doesn't know ({kind})", with_article(what)),
            Unexpected::Shape { what } => write!(f, "{what}"),
            Unexpected::Unreadable { what, why } => write!(f, "{what} it couldn't read ({why})"),
        }
    }
}

fn with_article(what: &str) -> String {
    let article = if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{article} {what}")
}

/// The fields a place is known to have, on the versions its reader was verified against: [`Fields::check`] names
/// every other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    /// Where (`status.json`, `the players reply`).
    pub place: &'static str,
    /// Every field it was seen with, whether Huragok uses it or not.
    pub known: &'static [&'static str],
}

impl Fields {
    /// Each of `keys` it doesn't know.
    pub fn check<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> Vec<Unexpected> {
        keys.into_iter().filter(|key| !self.known.contains(key)).map(|key| Unexpected::field(self.place, key)).collect()
    }
}

/// Failed reads in a row of a file the server rewrites: one is nothing (caught mid-write), `need` in a row is
/// [`Unexpected::Unreadable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Streak {
    need: u32,
    count: u32,
}

impl Streak {
    /// A streak that counts after `need` failures in a row (at least 1).
    pub const fn new(need: u32) -> Streak {
        Streak { need: if need == 0 { 1 } else { need }, count: 0 }
    }

    /// A failed read: true once, as the streak reaches `need`.
    pub fn failed(&mut self) -> bool {
        self.count = self.count.saturating_add(1);
        self.count == self.need
    }

    /// A good read (or the file gone, which is no failure): the streak starts again.
    pub fn read(&mut self) {
        self.count = 0;
    }
}

/// How sure a reader is, on one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Verified for its version, and it has met nothing it doesn't know (or the version isn't said yet).
    Verified,
    /// What it shows is unverified.
    Unverified {
        /// The server runs this version, newer than the reader's newest verified one.
        newer: Option<Version>,
        /// What it met that it doesn't know, the first [`KEPT`].
        unexpected: Vec<Unexpected>,
    },
}

impl Verdict {
    /// Whether it's verified.
    pub fn is_verified(&self) -> bool {
        matches!(self, Verdict::Verified)
    }
}

#[derive(Clone, Debug)]
struct Seen {
    reader: &'static Reader,
    unexpected: Vec<Unexpected>,
}

/// One server's guard over its readers: its version, and what each reader met that it doesn't know.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    version: Option<Version>,
    readers: Vec<Seen>,
}

impl Guard {
    /// A guard over these readers, on a server whose version isn't known yet.
    pub fn new(readers: &[&'static Reader]) -> Guard {
        Guard { version: None, readers: readers.iter().map(|reader| Seen { reader, unexpected: Vec::new() }).collect() }
    }

    /// The readers it guards.
    pub fn readers(&self) -> impl Iterator<Item = &'static Reader> + '_ {
        self.readers.iter().map(|seen| seen.reader)
    }

    /// The server's version, as it says it now. True when it's another than a version known before (a new program):
    /// what the readers met is forgotten, as it was the old program's.
    pub fn set_version(&mut self, version: Option<Version>) -> bool {
        let Some(version) = version else { return false };
        let other = self.version.is_some_and(|before| before != version);
        self.version = Some(version);
        if other {
            for seen in &mut self.readers {
                seen.unexpected.clear();
            }
        }
        other
    }

    /// The server's version, once said.
    pub fn version(&self) -> Option<Version> {
        self.version
    }

    /// `reader` met `what`. True when it's new for it (said once); a reader it doesn't guard, or one past [`KEPT`]
    /// things, takes nothing more.
    pub fn saw(&mut self, reader: &str, what: Unexpected) -> bool {
        let Some(seen) = self.readers.iter_mut().find(|seen| seen.reader.id == reader) else { return false };
        if seen.unexpected.contains(&what) || seen.unexpected.len() >= KEPT {
            return false;
        }
        seen.unexpected.push(what);
        true
    }

    /// Each of `found`, as [`Guard::saw`]: true when any was new.
    pub fn saw_all(&mut self, reader: &str, found: impl IntoIterator<Item = Unexpected>) -> bool {
        let mut new = false;
        for what in found {
            new |= self.saw(reader, what); // every one kept, not only up to the first new
        }
        new
    }

    /// What `reader` met is forgotten: for a reader that reads a whole surface afresh each time (a file the host edits),
    /// which then says all it meets now.
    pub fn forget(&mut self, reader: &str) {
        if let Some(seen) = self.readers.iter_mut().find(|seen| seen.reader.id == reader) {
            seen.unexpected.clear();
        }
    }

    /// What `reader` met that it doesn't know.
    pub fn unexpected(&self, reader: &str) -> &[Unexpected] {
        self.readers.iter().find(|seen| seen.reader.id == reader).map_or(&[], |seen| seen.unexpected.as_slice())
    }

    /// How sure `reader` is. A reader it doesn't guard is verified (it has nothing to say about it).
    pub fn verdict(&self, reader: &str) -> Verdict {
        let Some(seen) = self.readers.iter().find(|seen| seen.reader.id == reader) else { return Verdict::Verified };
        let newer = self.version.filter(|version| !seen.reader.covers(*version));
        if newer.is_none() && seen.unexpected.is_empty() {
            return Verdict::Verified;
        }
        Verdict::Unverified { newer, unexpected: seen.unexpected.clone() }
    }

    /// The readers whose newest verified version is older than the server's.
    pub fn behind(&self) -> Vec<&'static Reader> {
        let Some(version) = self.version else { return Vec::new() };
        self.readers().filter(|reader| !reader.covers(version)).collect()
    }

    /// Every unverified reader, in the order guarded.
    pub fn unverified(&self) -> Vec<&'static Reader> {
        self.readers().filter(|reader| !self.verdict(reader.id).is_verified()).collect()
    }
}

/// Names as one phrase: `a`, `a and b`, `a, b and c`.
pub fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;
