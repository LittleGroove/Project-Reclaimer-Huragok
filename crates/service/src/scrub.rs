//! Secrets, players' addresses and what names this computer taken out of text (X4).
//!
//! - [`scrub`]: `huragok report`'s rule, and the takeover's for the Python version's activity log as it comes into
//!   this Huragok's history (decided 4 December 2026). The values of the `secrets` given, a webhook's address, a bot
//!   token's shape and a `password = …` line's value go; so does every IP address but this machine's own
//!   (`127.0.0.1`, `0.0.0.0`, `::1`): Huragok keeps a player's addresses only in `player_ips` (90 days), never in a
//!   line.
//! - [`kept`]: every line Huragok keeps or sends (decided 24 December 2026: the startup log, the events and the
//!   histories, the servers' console lines, the warnings, the service's own printed output). The secrets given, a
//!   webhook's address and a bot token's shape go; a line's own words stay ("Discord refused the token: put the right
//!   one in" is said as it is), and so do its addresses (a server's, as it says where players join).
//!
//! Both hide what names this computer and its account (`process::private`: the profile folder becomes
//! `%USERPROFILE%` or `$HOME`, the account `%USERNAME%` or `$USER`, the computer `%COMPUTERNAME%` or `$HOSTNAME`).

use db::rusqlite::Connection;

/// What stands in for a secret.
pub const SECRET: &str = "(a secret, taken out)";
/// What stands in for an address.
pub const ADDRESS: &str = "(an address)";

/// The `secrets` table's values to take out of text: each that is text, read one by one (a secret of raw bytes, as the
/// stand-in key is, can't show in a line). Read as text all at once, as `huragok report` did, one of raw bytes failed
/// the whole read and left none to take out by value (found 4 December 2026, the takeover's test with the Python
/// exporter's own export: its stand-in key is 32 raw bytes).
pub fn secrets(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT value FROM secrets")
        .and_then(|mut statement| {
            let values = statement.query_map([], |row| {
                let value = row.get_ref(0)?;
                Ok(value.as_bytes().ok().and_then(|bytes| std::str::from_utf8(bytes).ok()).map(str::to_owned))
            })?;
            Ok(values.flatten().flatten().collect())
        })
        .unwrap_or_default()
}

/// Takes every secret and every player's address out of `text`: the `secrets` given (their values), a webhook's
/// address, anything shaped like a bot token, a `password`/`token`/`secret`/`key` line's value, and IP addresses but
/// this machine's own; and hides what names this computer and its account (`process::private`).
pub fn scrub(text: &str, secrets: &[String]) -> String {
    let text = by_value(text, secrets);
    let lines: Vec<String> = text.lines().map(scrub_line).collect();
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    process::private::hide(&out).into_owned()
}

/// A line as Huragok may keep or send it (decided 24 December 2026): the `secrets` given (their values), a webhook's
/// address and anything shaped like a bot token taken out, and what names this computer and its account hidden
/// (`process::private`). Its own words and its addresses stay, unlike [`scrub`]'s.
pub fn kept(text: &str, secrets: &[String]) -> String {
    let text = by_value(text, secrets);
    let text = words(&text, false);
    process::private::hide(&text).into_owned()
}

/// The `secrets` given taken out by their values (six characters or more: a shorter one would take ordinary words).
fn by_value(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|s| s.len() >= 6) {
        text = text.replace(secret.as_str(), SECRET);
    }
    text
}

/// The servers folder reader's words for a value that wasn't text, before it stopped saying the value (audit
/// 2026-12-07, H4): "password should be text in quotes, not 31415926". Lines in the log kept a year still say it.
const SAID_BACK: &str = " should be text in quotes, not ";

fn scrub_line(line: &str) -> String {
    // `password = "…"`, `token: …` and the like: the value goes, digits too (a console password can be a number). The
    // words are found in the line's ASCII lower case, which keeps every byte where it is: a full lower case changes
    // some characters' lengths (Turkish İ: 2 bytes to 3), and a place found in it, used on the line, could fall inside
    // a character (a panic) or miss the value (audit 2026-12-07, B5)
    let lower = line.to_ascii_lowercase();
    for word in ["password", "passwd", "token", "secret", "webhook", "api_key", "apikey", "seed"] {
        for (at, _) in lower.match_indices(word) {
            let rest = &line[at + word.len()..];
            let rest_trimmed = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.');
            if let Some(said) = rest_trimmed.strip_prefix(SAID_BACK) {
                let end = said.find(". ").unwrap_or_else(|| said.trim_end_matches('.').len());
                let head = &line[..line.len() - said.len()];
                return words(&format!("{head}{SECRET}{}", &said[end..]), true);
            }
            let gap = rest.len() - rest_trimmed.len();
            let after = rest_trimmed.trim_start();
            if let Some(value) = after.strip_prefix('=').or_else(|| after.strip_prefix(':')) {
                let value = value.trim();
                let keeps = value.is_empty() || value == "true" || value == "false";
                if !keeps {
                    let head = &line[..at + word.len() + gap];
                    return words(&format!("{head} = {SECRET}"), true);
                }
            }
        }
    }
    words(line, true)
}

/// Words: a webhook's address, a token's shape, and with `addresses` an IP address.
fn words(line: &str, addresses: bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(&scrub_word(word, addresses));
            word.clear();
        }
    };
    for c in line.chars() {
        if c.is_whitespace() || matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '<' | '>' | '=') {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn scrub_word(word: &str, addresses: bool) -> String {
    let lower = word.to_lowercase();
    if lower.contains("/api/webhooks/") || lower.contains("discordapp.com/api/webhooks") {
        return SECRET.to_owned();
    }
    // A bot token: three dot-separated parts of letters, digits, - and _, the first long
    let parts: Vec<&str> = word.trim_end_matches(['.', ':']).split('.').collect();
    if parts.len() == 3 && parts[0].len() >= 20 && parts[2].len() >= 20 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')) {
        return SECRET.to_owned();
    }
    if addresses { scrub_addresses(word) } else { word.to_owned() }
}

/// IP addresses in a word (with a port or not) taken out, this machine's own kept.
fn scrub_addresses(word: &str) -> String {
    let trimmed = word.trim_end_matches(['.', ':']);
    let tail = &word[trimmed.len()..];
    // IPv4, perhaps with a port
    let host = trimmed.rsplit_once(':').filter(|(h, p)| h.contains('.') && p.chars().all(|c| c.is_ascii_digit())).map_or(trimmed, |(h, _)| h);
    let host = host.trim_start_matches(|c: char| !c.is_ascii_digit());
    if let Ok(address) = host.parse::<std::net::Ipv4Addr>() {
        if address.is_loopback() || address.is_unspecified() {
            return word.to_owned();
        }
        return word.replacen(host, ADDRESS, 1);
    }
    // IPv6, perhaps in brackets with a port
    let bare = trimmed.trim_start_matches('[').split(']').next().unwrap_or(trimmed);
    if bare.matches(':').count() >= 2
        && let Ok(address) = bare.parse::<std::net::Ipv6Addr>()
    {
        if address.is_loopback() || address.is_unspecified() {
            return word.to_owned();
        }
        // A time (12:30:45) isn't an address: an address has a letter, a `::`, or eight parts
        if bare.contains("::") || bare.chars().any(|c| c.is_ascii_alphabetic()) || bare.matches(':').count() == 7 {
            return format!("{}{tail}", word[..trimmed.len()].replacen(bare, ADDRESS, 1));
        }
    }
    word.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_secret_that_is_text_is_read_whatever_else_the_table_holds() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE secrets (name TEXT PRIMARY KEY, value BLOB NOT NULL, set_at INTEGER NOT NULL) STRICT").unwrap();
        conn.execute("INSERT INTO secrets VALUES ('standin_key', ?1, 1)", [vec![0xffu8, 0xfe, 0x00, 0x81, 0x7f]]).unwrap();
        conn.execute("INSERT INTO secrets VALUES ('discord_token', ?1, 1)", [b"a-token-of-text".to_vec()]).unwrap();
        assert_eq!(secrets(&conn), ["a-token-of-text"], "the raw bytes passed over, the text kept");
        assert_eq!(scrub("signed in with a-token-of-text", &secrets(&conn)), format!("signed in with {SECRET}"));
        // No table at all: nothing, not a failure
        assert!(secrets(&Connection::open_in_memory().unwrap()).is_empty());
    }

    /// A kept line loses its secrets (by value and by shape) and what names this computer, never its own words or a
    /// server's address; a report's loses those too (decided 24 December 2026).
    #[test]
    fn a_kept_line_loses_its_secrets_and_the_computers_names_but_keeps_its_words() {
        // Made up, and joined here from its three parts so the source holds nothing shaped like a bot token (GitHub's
        // push protection refuses one, 25 December 2026).
        let token = ["MTIzNDU2Nzg5MDEyMzQ1Njc4", "GhIjKl", "abcdefghijklmnopqrstuvwxyz0123"].join(".");
        let hook = "https://discord.com/api/webhooks/123/abcdef";
        let line = format!("posted with {token} to {hook}; signed in with a-token-of-text");
        assert_eq!(kept(&line, &["a-token-of-text".into()]), format!("posted with {SECRET} to {SECRET}; signed in with {SECRET}"));
        for same in [
            "Discord refused the token: put the right one in Huragok",
            "[Alpha] started (process 24264); players join at 192.168.1.20:46301",
            "password = hunter2 stays in a line Huragok writes itself",
            "",
        ] {
            assert_eq!(kept(same, &[]), same);
        }
        assert_eq!(kept("a\r\nb\n", &[]), "a\r\nb\n", "its line ends as they were");
        // This computer's own profile folder, as the service reads it
        let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        if let Ok(profile) = std::env::var(variable)
            && process::private::hide(&profile) != profile
        {
            let mark = process::private::System::HERE.placeholders().profile;
            assert_eq!(kept(&format!("opened {profile}"), &[]), format!("opened {mark}"));
            assert_eq!(scrub(&format!("opened {profile} from 192.168.1.20"), &[]), format!("opened {mark} from {ADDRESS}"));
        }
    }

    /// A character whose lower case is longer or shorter (Turkish İ, the Kelvin sign) before a secret's word: never a
    /// panic, and the value still goes (audit 2026-12-07, B5).
    #[test]
    fn a_value_goes_and_nothing_panics_whatever_characters_come_before_its_word() {
        assert_eq!(scrub("İbo: tokenı", &[]), "İbo: tokenı", "no value: kept, never a panic");
        for line in ["İİ password = hunter2", "\u{212a}elvin's password: hunter2", "İbrahim said token=hunter2"] {
            let out = scrub(line, &[]);
            assert!(!out.contains("hunter2") && out.contains(SECRET), "{line} -> {out}");
        }
        assert_eq!(scrub("İİ password = hunter2", &[]), format!("İİ password = {SECRET}"));
    }

    /// A password made of digits goes like any other, and the servers folder reader's old words that said one back
    /// lose it too (audit 2026-12-07, H4).
    #[test]
    fn a_password_made_of_digits_goes() {
        for line in [
            "password = 31415926",
            "rcon_password: 31415926",
            "Server folders: /srv/a/dedicated.toml [rcon]: password should be text in quotes, not 31415926. Its servers are left out until that's fixed",
            "dedicated.toml [[server]] 1: rcon_password should be text in quotes, not 31415926",
        ] {
            let out = scrub(line, &[]);
            assert!(!out.contains("31415926") && out.contains(SECRET), "{line} -> {out}");
        }
        assert_eq!(
            scrub("a.toml: password should be text in quotes, not 31415926. Its servers are left out", &[]),
            format!("a.toml: password should be text in quotes, not {SECRET}. Its servers are left out")
        );
        for kept in ["voice = true", "secret = false", "password ="] {
            assert_eq!(scrub(kept, &[]), kept);
        }
    }
}
