//! Whether a new version came up (D25: one that can't start within 2 minutes is put back by itself, saying why). There's
//! no start loop (A3), so the version that put it in watches it: it lets go of the data folder, starts the new one, and
//! looks once a second until the new one has proven itself, or it puts its own version back and starts that.
//!
//! - **Proven:** the new version records `installs.proven` once it has run long enough (the service's
//!   `PROVEN_AFTER`). Until then the previous version is kept, and Clean up doesn't offer it.
//! - **Came up and answers:** it answers `status` over the local connection as the version it was meant to be, within
//!   [`UP_WITHIN`]. One that answers as another version isn't what its release said it was.
//! - **Gone:** its process ended, nobody holds the data folder's lock and nothing answers, for [`GONE_FOR`] (a fresh
//!   start of its own, after a panic, takes the lock again within a second or two).
//! - Answering but never recording its proof (its database refusing it) is kept after [`PROVE_WITHIN`]: it runs.
//!
//! Pure: what's looked at comes in as a [`Look`], the time as a length since the new version was started.

use std::time::Duration;

/// A new version must come up and answer within this (D25: 2 minutes).
pub const UP_WITHIN: Duration = Duration::from_secs(120);
/// Ended, with nothing holding the data folder or answering, this long: gone.
pub const GONE_FOR: Duration = Duration::from_secs(15);
/// Answering, but no proof recorded by then: kept, as it runs.
pub const PROVE_WITHIN: Duration = Duration::from_secs(240);

/// One look at the new version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// How long since it was started.
    pub at: Duration,
    /// The version that answered `status`, if one did.
    pub answered: Option<String>,
    /// Its process number, as it answered.
    pub pid: Option<u32>,
    /// Someone holds the data folder's lock.
    pub held: bool,
    /// The process started for it is still running.
    pub alive: bool,
    /// It has recorded `installs.proven`.
    pub proven: bool,
}

/// What the watch says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Not yet known: look again.
    Wait,
    /// It has proven itself (or answers and runs, its proof unrecorded): it stays.
    Stays,
    /// It didn't come up: put the previous version back, saying why. `running` is the process to end first (it
    /// holds on, not answering), if one is known.
    PutBack {
        /// Why, as said.
        why: String,
        /// Still running: end it first.
        running: Option<u32>,
    },
}

/// The watch over one new version.
#[derive(Clone, Debug)]
pub struct Watch {
    version: String,
    answered: bool,
    pid: Option<u32>,
    gone_since: Option<Duration>,
}

impl Watch {
    /// Watching `version`, just started as process `pid`.
    pub fn new(version: &str, pid: Option<u32>) -> Watch {
        Watch { version: version.to_string(), answered: false, pid, gone_since: None }
    }

    /// It has answered as itself at least once.
    pub fn answered(&self) -> bool {
        self.answered
    }

    /// One look.
    pub fn look(&mut self, look: &Look) -> Verdict {
        if look.proven {
            return Verdict::Stays;
        }
        if let Some(said) = look.answered.as_deref() {
            if !crate::version::same(said, &self.version) {
                return Verdict::PutBack {
                    why: format!("its release said it was {}, but it runs as {said}", self.version),
                    running: look.pid.or(self.pid),
                };
            }
            self.answered = true;
            self.pid = look.pid.or(self.pid);
        }
        let gone = !look.alive && !look.held && look.answered.is_none();
        if gone {
            let since = *self.gone_since.get_or_insert(look.at);
            if look.at.saturating_sub(since) >= GONE_FOR {
                let why = if self.answered {
                    format!("it stopped {} after it started, before it had proven itself", said(since))
                } else if since <= GONE_FOR {
                    "it ended at once, without coming up".to_string()
                } else {
                    format!("it ended {} after it started, without coming up", said(since))
                };
                return Verdict::PutBack { why, running: None };
            }
        } else {
            self.gone_since = None;
        }
        if !self.answered && look.at >= UP_WITHIN {
            return Verdict::PutBack {
                why: format!("it didn't come up and answer within {}", said(UP_WITHIN)),
                running: look.alive.then_some(self.pid).flatten(),
            };
        }
        if self.answered && look.at >= PROVE_WITHIN && (look.held || look.answered.is_some()) {
            return Verdict::Stays;
        }
        Verdict::Wait
    }
}

/// A length of time as said: `2 minutes`, `40 s`.
fn said(length: Duration) -> String {
    let seconds = length.as_secs();
    match seconds {
        60 => "1 minute".to_string(),
        s if s >= 60 && s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> Look {
        Look { at: Duration::from_secs(seconds), ..Look::default() }
    }

    fn up(seconds: u64, version: &str) -> Look {
        Look { answered: Some(version.into()), pid: Some(7), held: true, alive: true, ..at(seconds) }
    }

    #[test]
    fn one_that_dies_at_once_is_put_back_within_the_limit() {
        let mut watch = Watch::new("0.8.1", Some(5));
        assert_eq!(watch.look(&at(0)), Verdict::Wait);
        assert_eq!(watch.look(&at(10)), Verdict::Wait);
        let verdict = watch.look(&at(15));
        assert_eq!(verdict, Verdict::PutBack { why: "it ended at once, without coming up".into(), running: None });
    }

    #[test]
    fn one_that_comes_up_and_proves_itself_stays() {
        let mut watch = Watch::new("0.8.1", Some(5));
        assert_eq!(watch.look(&Look { alive: true, ..at(1) }), Verdict::Wait, "starting");
        assert_eq!(watch.look(&up(5, "v0.8.1")), Verdict::Wait, "up, not proven yet");
        assert!(watch.answered());
        assert_eq!(watch.look(&up(130, "0.8.1")), Verdict::Wait, "answering past 2 minutes is fine");
        assert_eq!(watch.look(&Look { proven: true, ..up(150, "0.8.1") }), Verdict::Stays);
    }

    #[test]
    fn one_that_never_answers_within_two_minutes_is_put_back_and_ended_first() {
        let mut watch = Watch::new("0.8.1", Some(5));
        let hung = |s| Look { alive: true, held: true, ..at(s) };
        assert_eq!(watch.look(&hung(60)), Verdict::Wait);
        let verdict = watch.look(&hung(120));
        assert_eq!(verdict, Verdict::PutBack { why: "it didn't come up and answer within 2 minutes".into(), running: Some(5) });
    }

    #[test]
    fn one_that_stops_after_answering_before_its_proof_is_put_back() {
        let mut watch = Watch::new("0.8.1", Some(5));
        watch.look(&up(5, "0.8.1"));
        assert_eq!(watch.look(&at(40)), Verdict::Wait, "a moment without it: a fresh start of its own takes the lock again");
        assert_eq!(watch.look(&up(42, "0.8.1")), Verdict::Wait, "and it's back");
        assert_eq!(watch.look(&at(60)), Verdict::Wait);
        let verdict = watch.look(&at(75));
        assert_eq!(verdict, Verdict::PutBack { why: "it stopped 1 minute after it started, before it had proven itself".into(), running: None });
    }

    #[test]
    fn one_that_answers_as_another_version_isnt_what_its_release_said() {
        let mut watch = Watch::new("0.8.1", Some(5));
        let verdict = watch.look(&up(5, "0.8.0"));
        assert_eq!(verdict, Verdict::PutBack { why: "its release said it was 0.8.1, but it runs as 0.8.0".into(), running: Some(7) });
    }

    #[test]
    fn one_that_answers_but_cant_record_its_proof_is_kept_once_its_had_long_enough() {
        let mut watch = Watch::new("0.8.1", None);
        watch.look(&up(5, "0.8.1"));
        assert_eq!(watch.look(&up(200, "0.8.1")), Verdict::Wait);
        assert_eq!(watch.look(&up(240, "0.8.1")), Verdict::Stays);
    }

    #[test]
    fn the_limits_are_d25s() {
        assert_eq!(UP_WITHIN, Duration::from_secs(120), "D25: 2 minutes");
        assert!(GONE_FOR < UP_WITHIN && PROVE_WITHIN > UP_WITHIN);
    }
}
