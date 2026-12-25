//! What a mute silences, and whether they're told (the ONI RCON package's P15, in the one mutes table). Behaviour from
//! ONI RCON's spec, `design/oni-rcon/04` (F1 MUTE); the console's words as Project Reclaimer 0.10.12 takes them,
//! checked on a real server (3 December 2026, `design/moderation-additions.md`):
//!
//! - `mute <player> [voice|text|all] [time] [reason] [shadow]`: the kind is read only right after the player, a time
//!   only after that, and `shadow` only as the last argument, which is always the flag ("shadow" alone as a reason is
//!   read as it). Without a kind it's `all`.
//! - **One mute a player**: a new one takes the place of the last (a text mute after a voice mute leaves text only),
//!   and `players` says only `muted`. `unmute` lifts it, whatever its kind.
//! - A mute that isn't a shadow one is said in the lobby's chat ("Bravo was voice-muted by Alice."); a shadow mute is
//!   said nowhere: they aren't told, their chat looks sent and their microphone works, but nobody else hears them
//!   (staff whose role has `see.shadowmuted`, the standard Mod and above, read it, tagged).
//!
//! So what Huragok keeps (several mutes may be in force: a strike's and a moderator's) is put on a server as one:
//! [`effective`], never weaker than any mute in force. **Mutes stack** (decided 3 December 2026): one started while
//! others are on counts its time from where the last of them ends (`Book::mute_stack_end`), so the server's one mute
//! runs until the stack's end, and nothing is refused for being weaker.

use std::fmt;

use crate::book::MuteRow;

/// What a mute silences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MuteKind {
    /// Their voice and their chat.
    #[default]
    All,
    /// Their voice only: they can still type.
    Voice,
    /// Their chat only: they can still talk.
    Text,
}

impl MuteKind {
    /// As `mutes.kind` keeps it and the console takes it.
    pub const fn word(self) -> &'static str {
        match self {
            MuteKind::All => "all",
            MuteKind::Voice => "voice",
            MuteKind::Text => "text",
        }
    }

    /// From `mutes.kind`, an event's `kind`, or what's typed (`both` is `all`).
    pub fn parse(text: &str) -> Option<MuteKind> {
        match text.trim().to_lowercase().as_str() {
            "all" | "both" => Some(MuteKind::All),
            "voice" => Some(MuteKind::Voice),
            "text" | "chat" => Some(MuteKind::Text),
            _ => None,
        }
    }

    /// Both kinds together: voice and text is all.
    pub fn and(self, other: MuteKind) -> MuteKind {
        if self == other { self } else { MuteKind::All }
    }

    /// How a line says it: "muted", "voice-muted", "text-muted".
    pub const fn muted(self) -> &'static str {
        match self {
            MuteKind::All => "muted",
            MuteKind::Voice => "voice-muted",
            MuteKind::Text => "text-muted",
        }
    }
}

impl fmt::Display for MuteKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// How a mute is given: what it silences, and whether they're told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MuteHow {
    /// What it silences.
    pub kind: MuteKind,
    /// They aren't told: their chat looks sent to them, and nobody else hears them.
    pub shadow: bool,
}

impl MuteHow {
    /// A shadow mute of this kind.
    pub const fn shadow(kind: MuteKind) -> MuteHow {
        MuteHow { kind, shadow: true }
    }

    /// A mute of both, told: every mute before kinds came.
    pub fn plain(self) -> bool {
        self == MuteHow::default()
    }

    /// How a line says it: "muted", "voice-muted", "shadow-muted (voice)".
    pub fn said(self) -> String {
        match (self.shadow, self.kind) {
            (false, kind) => kind.muted().to_owned(),
            (true, MuteKind::All) => "shadow-muted".to_owned(),
            (true, kind) => format!("shadow-muted ({kind})"),
        }
    }

    /// What it leaves them, for whoever gave it: "they can still type", "they aren't told".
    pub fn note(self) -> String {
        let left = match self.kind {
            MuteKind::All => "",
            MuteKind::Voice => "they can still type",
            MuteKind::Text => "they can still talk",
        };
        let shadow = if self.shadow { "they aren't told: what they say looks sent to them, and nobody else hears it" } else { "" };
        [left, shadow].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("; ")
    }
}

/// Whether a word is one the console's `mute` reads as how (a kind, or `shadow`): a reason that's only that word gets a
/// full stop ([`mute_args`]).
pub fn is_how(word: &str) -> bool {
    word.eq_ignore_ascii_case("shadow") || MuteKind::parse(word).is_some()
}

/// The console's `mute`, as 0.10.12 reads its arguments: a mute of both, told, as it always was (`<id> [time]
/// <reason>`); any other with its kind right after the player and `shadow` last. A reason the console would read as
/// something else (a kind word with nothing before it, or `shadow` last) gets a full stop.
pub fn mute_args(id: &str, how: MuteHow, seconds: Option<i64>, reason: &str) -> Vec<String> {
    let mut args = vec![id.to_owned()];
    if !how.plain() {
        args.push(how.kind.word().to_owned());
    }
    if let Some(seconds) = seconds {
        args.push(format!("{}s", seconds.max(1)));
    }
    let mut reason = reason.trim().to_owned();
    let read_otherwise = reason.eq_ignore_ascii_case("shadow") || (how.plain() && seconds.is_none() && is_how(&reason));
    if read_otherwise {
        reason.push('.');
    }
    if !reason.is_empty() {
        args.push(reason);
    }
    if how.shadow {
        args.push("shadow".to_owned());
    }
    args
}

/// The one mute a server holds for every mute of theirs in force at `now`: what any of them silences (voice and text
/// add up to all), a shadow mute only if every one is (one they were told of, they know of), until the longest ends.
/// `None` when none is in force.
pub fn effective(mutes: &[MuteRow], now: i64) -> Option<(MuteHow, Option<i64>)> {
    let mut found: Option<(MuteHow, Option<i64>)> = None;
    for mute in mutes.iter().filter(|m| m.in_force(now)) {
        let how = mute.how;
        found = Some(match found {
            None => (how, mute.ends),
            Some((so_far, ends)) => (
                MuteHow { kind: so_far.kind.and(how.kind), shadow: so_far.shadow && how.shadow },
                match (ends, mute.ends) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    _ => None,
                },
            ),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "e4268fd06df54314eebef2c8ab399429a2d35d2fb858e0491c12e2390a91df0e";

    fn row(kind: MuteKind, shadow: bool, ends: Option<i64>) -> MuteRow {
        MuteRow { id: 1, player: 1, time: 0, by_name: "Mod".into(), reason: String::new(), duration: None, starts: Some(0), ends, how: MuteHow { kind, shadow } }
    }

    #[test]
    fn a_plain_mute_is_sent_as_it_always_was_and_any_other_with_its_kind_and_shadow_last() {
        assert_eq!(mute_args(ID, MuteHow::default(), Some(120), "spam"), [ID, "120s", "spam"]);
        assert_eq!(mute_args(ID, MuteHow::default(), None, "spam"), [ID, "spam"]);
        let voice = MuteHow { kind: MuteKind::Voice, shadow: false };
        assert_eq!(mute_args(ID, voice, Some(120), "mic spam"), [ID, "voice", "120s", "mic spam"]);
        assert_eq!(mute_args(ID, MuteHow::shadow(MuteKind::All), None, "spam"), [ID, "all", "spam", "shadow"]);
        assert_eq!(mute_args(ID, MuteHow::shadow(MuteKind::Text), Some(60), ""), [ID, "text", "60s", "shadow"]);
    }

    #[test]
    fn a_reason_the_console_would_read_as_a_kind_or_the_shadow_flag_gets_a_full_stop() {
        // 0.10.12 reads `mute <id> 120s shadow` as a shadow mute with no reason (checked 3 December 2026)
        assert_eq!(mute_args(ID, MuteHow::default(), Some(120), "shadow"), [ID, "120s", "shadow."]);
        assert_eq!(mute_args(ID, MuteHow::default(), None, "voice"), [ID, "voice."]);
        // After a time or a kind, a kind word is only a reason
        assert_eq!(mute_args(ID, MuteHow::default(), Some(60), "text"), [ID, "60s", "text"]);
        assert_eq!(mute_args(ID, MuteHow::shadow(MuteKind::Voice), None, "shadow"), [ID, "voice", "shadow.", "shadow"]);
    }

    #[test]
    fn mutes_in_force_add_up_and_a_shadow_only_while_every_one_is() {
        assert_eq!(effective(&[], 5), None);
        let voice = row(MuteKind::Voice, true, Some(100));
        let text = row(MuteKind::Text, true, Some(50));
        assert_eq!(effective(&[voice.clone(), text.clone()], 5), Some((MuteHow::shadow(MuteKind::All), Some(100))));
        let told = row(MuteKind::Voice, false, None);
        assert_eq!(effective(&[voice.clone(), told], 5), Some((MuteHow { kind: MuteKind::Voice, shadow: false }, None)));
        // One run out counts no more
        assert_eq!(effective(&[voice, text], 60), Some((MuteHow::shadow(MuteKind::Voice), Some(100))));
    }

    #[test]
    fn how_a_mute_is_said() {
        assert_eq!(MuteHow::default().said(), "muted");
        assert_eq!(MuteHow { kind: MuteKind::Voice, shadow: false }.said(), "voice-muted");
        assert_eq!(MuteHow::shadow(MuteKind::All).said(), "shadow-muted");
        assert_eq!(MuteHow::shadow(MuteKind::Text).said(), "shadow-muted (text)");
        assert_eq!(MuteHow::default().note(), "");
        assert!(MuteHow::shadow(MuteKind::Voice).note().starts_with("they can still type; they aren't told"));
    }
}
