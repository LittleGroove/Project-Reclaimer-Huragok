//! What the ledger (`actions`) records, and what an action reads like (the Python version's `ledger.py`).
//!
//! **A ban is for good; anything timed is a kick** (decided 30 October 2026). Underneath, a kick with a time
//! is the server's timed ban: it refuses them at the door ("You are banned from this server for another 6 days.
//! Reason: …"), holds with Huragok down, and blocks their address and device too. The ledger keeps it as a `ban` with a
//! duration, and everything that shows it calls it a kick ([`shown_kind`]).

use std::fmt;

use serde_json::Value;

use crate::time::describe_time;

/// What was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A private warning, recorded.
    Warn,
    /// Nobody hears their voice or reads their chat.
    Mute,
    /// A mute lifted.
    Unmute,
    /// Off the server: the server's own kick (out 10, 30, 60, then 120 minutes).
    Kick,
    /// The server's ban: for good, or with a time (a kick, as players read it).
    Ban,
    /// A ban lifted.
    Unban,
    /// Let back from a kick.
    Pardon,
}

impl Kind {
    /// As `actions.kind` keeps it, and as the console's command is called.
    pub const fn word(self) -> &'static str {
        match self {
            Kind::Warn => "warn",
            Kind::Mute => "mute",
            Kind::Unmute => "unmute",
            Kind::Kick => "kick",
            Kind::Ban => "ban",
            Kind::Unban => "unban",
            Kind::Pardon => "pardon",
        }
    }

    /// From `actions.kind`, or an event's name.
    pub fn parse(text: &str) -> Option<Kind> {
        Some(match text {
            "warn" => Kind::Warn,
            "mute" => Kind::Mute,
            "unmute" => Kind::Unmute,
            "kick" => Kind::Kick,
            "ban" => Kind::Ban,
            "unban" => Kind::Unban,
            "pardon" => Kind::Pardon,
            _ => return None,
        })
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// What to call an action: a ban with a time is a kick that long; letting someone back is "let back".
pub fn shown_kind(kind: Kind, duration: Option<i64>) -> &'static str {
    match kind {
        Kind::Ban if duration.is_some() => "kick",
        Kind::Pardon => "let back",
        other => other.word(),
    }
}

/// How the ledger keeps an event rule's act (`actions.source`): its kick, mute, team move or shuffle. **Logged, and
/// moderation never acts on it** (the host, 26 December 2026; `design/event-rules-next.md`, "Logged, but moderation
/// takes no extra action"): whatever decides something from past kicks or mutes leaves it out, and whatever only
/// shows them keeps it, said as a rule's. Its `reason` is already the words to show ("removed by rule “…”: …"), its
/// `by_name` Huragok's own; nothing of it is in force (no `strikes`, `standing` or `mutes` row).
pub const RULE_SOURCE: &str = "rule";

/// Who acted, wherever a rule's act is shown: a rule, never a person (nor Huragok's own name, which its row keeps).
pub const BY_A_RULE: &str = "a rule";

/// Who acted, as a list shows it: [`BY_A_RULE`] for a rule's act, else as the ledger has them.
pub fn shown_by(source: &str, by_name: &str) -> String {
    if source == RULE_SOURCE { BY_A_RULE.to_owned() } else { by_name.to_owned() }
}

/// What a player reads after the reason for a mute, kick or ban that reaches every server (decided 21
/// November 2026).
pub const EVERY_SERVER_NOTE: &str = "(every server)";

/// What a kick with a time gives the server as the ban's reason: the player reads it as they're removed, and every
/// time they try to join (with the server's own "for another …" before it).
pub fn kick_reason(seconds: u64, reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        format!("Kicked off every server for {}.", describe_time(seconds))
    } else {
        format!("Kicked off every server for {}: {reason}", describe_time(seconds))
    }
}

/// What a kick was for, without what [`kick_reason`] put in front of it for the player, or the every-server note
/// after it: for lists, which say it's a kick, how long, and where, themselves (`ledger.py`'s `plain_reason`).
pub fn plain_kick_reason(text: &str) -> String {
    let mut text = text.trim();
    for head in ["Kicked off every server for ", "Kicked for "] {
        if let Some(rest) = text.strip_prefix(head)
            && let Some(cut) = rest.find([':', '.'])
        {
            text = rest[cut + 1..].trim_start();
            break;
        }
    }
    text.strip_suffix(EVERY_SERVER_NOTE).unwrap_or(text).trim_end().to_owned()
}

/// A reason as it's sent with a mute or a ban that has no time of its own: a reason that alone reads as a time ("30
/// minutes", "7d") gets a full stop, or the server would take it for how long, and a ban for good would end in 30
/// minutes (`ledger.py:232`).
pub fn sent_reason(reason: &str) -> String {
    let text = reason.trim();
    let mut chars = text.chars().peekable();
    let mut digits = 0;
    while chars.peek().is_some_and(char::is_ascii_digit) {
        chars.next();
        digits += 1;
    }
    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        chars.next();
    }
    let letters: String = chars.collect();
    if digits > 0 && !letters.is_empty() && letters.chars().all(|c| c.is_ascii_alphabetic()) {
        format!("{text}.")
    } else {
        text.to_owned()
    }
}

/// When something the server announces ends, as seconds since 1970, from its `expires`: seconds or milliseconds,
/// a time or seconds from now (servers have written each). `None` for none (0, missing, not a number): for good.
/// One place for what the Python version guessed in four (`automod.py:603`, `:1817`, `history.py:57`, `across.py:660`).
pub fn expires_at(value: Option<&Value>, now: i64) -> Option<i64> {
    let number = match value? {
        Value::Number(n) => n.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    let seconds = if number > 1e11 { number / 1000.0 } else { number };
    // A time since 1970 (anything past 2001), else seconds from now.
    let at = if seconds > 1e9 { seconds } else { now as f64 + seconds };
    Some(at.round() as i64)
}

/// A time a server wrote (`banned_at`, `added_at`): seconds or milliseconds since 1970. `None` when it isn't one.
pub fn time_at(value: Option<&Value>) -> Option<i64> {
    let number = match value? {
        Value::Number(n) => n.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    Some((if number > 1e11 { number / 1000.0 } else { number }).round() as i64)
}

/// How long is left, in its two largest units: "2 days 3 hours", "45 minutes" (the Python version's
/// `describe_seconds`).
pub fn describe_left(seconds: i64) -> String {
    let mut left = seconds.max(1);
    let mut parts = Vec::new();
    for (size, word) in [(86_400, "day"), (3_600, "hour"), (60, "minute"), (1, "second")] {
        if left >= size {
            let count = left / size;
            left %= size;
            parts.push(format!("{count} {word}{}", if count == 1 { "" } else { "s" }));
        }
        if parts.len() == 2 || (!parts.is_empty() && size == 60) {
            break;
        }
    }
    parts.join(" ")
}

/// 12m, 3h, 2d: how long, in its largest unit (lists).
pub fn ago(seconds: i64) -> String {
    let seconds = seconds.max(0);
    for (size, unit) in [(86_400, "d"), (3_600, "h"), (60, "m")] {
        if seconds >= size {
            return format!("{}{unit}", seconds / size);
        }
    }
    format!("{seconds}s")
}
