//! Which Project Reclaimer a server runs: its version, as servers and releases say it, and what changed with one.

use std::fmt;

/// A Project Reclaimer version: `0.9.18`, `0.10.9`. Only the numbers count (a `-beta` or `+build` is left off).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// The first number.
    pub major: u32,
    /// The second.
    pub minor: u32,
    /// The third (0 when it isn't given).
    pub patch: u32,
}

impl Version {
    /// 0.10.0: from here on every server.log line starts with what it's about (`[server] `, `[rcon] `…), a player is
    /// let in under a number with no name yet, and 0.9's name-first lines are gone.
    pub const TAGGED: Version = Version::new(0, 10, 0);

    /// `major.minor.patch`.
    pub const fn new(major: u32, minor: u32, patch: u32) -> Version {
        Version { major, minor, patch }
    }

    /// From the way a server or a release says it: `"0.10.9"`, `"v0.9.21"`, `"0.10.0-beta.1"`, `"0.9"`.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let numbers = text.split(['-', '+']).next()?;
        let mut parts = numbers.split('.');
        let number = |part: Option<&str>| part.filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
        let major = number(parts.next())?;
        let minor = number(parts.next())?;
        let patch = match parts.next() {
            None => 0,
            some => number(some)?,
        };
        parts.next().is_none().then_some(Version { major, minor, patch })
    }

    /// Whether its server.log lines carry tags (0.10 and later).
    pub fn tags_its_lines(self) -> bool {
        self >= Version::TAGGED
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}
