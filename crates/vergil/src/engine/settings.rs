//! Vergil's settings, from the database's `settings` rows (05: typed and checked here, the defaults here, only a
//! changed value stored). The keys follow the Python version's settings.toml and commands.toml, a table and a key
//! joined by a dot, so the exporter writes them as they were:
//!
//! | Key | Default | What |
//! |---|---|---|
//! | `dry_run` | false | all of Huragok holds back: the staff's actions too |
//! | `automod.enabled` | true | Vergil watches chat and names at all |
//! | `automod.dry_run` | false | Vergil's own catches are only recorded (a server's own `automod` wins) |
//! | `automod.name` | "Vergil" | who players read acted, for Vergil's own actions |
//! | `automod.forget_after_days` | 0 | strikes older than this stop counting (0: never) |
//! | `automod.exempt_roles` | ["admin", "faculty"] | ranks Vergil never catches (the host too, wherever faculty are: D24) |
//! | `automod.check_names` | true | the word rules' words keep names out too |
//! | `automod.name_match` | "anywhere" | how a word catches a name: `anywhere` or `words` |
//! | `automod.moderators_kick_at_most` | "1d" | the longest kick below an admin gives |
//! | `automod.cooldown_seconds`, `automod.split_seconds` | 10, 10 | a burst is one strike; a word split over lines |
//! | `automod.messages` | {} | the host's own lines: `chat`, `name`, `manual`, `next`, `muted`, `public` |
//! | `commands.prefix` | "!" | what commands start with (never `/`: the game's) |
//! | `commands.cooldown_seconds` | 3 | between uses of a command, per player; admins and faculty wait for nothing |
//! | `commands.max_reply_lines` | 8 | lines in one reply |
//! | `source.url` | the original's | where Huragok's source is published, as `!source` says it (P45): the original Huragok's (`lore::credits::SOURCE`) unless the host sets another, as a modified Huragok does |
//! | `findings.act.kick_votes`, `.kill_burst`, `.kill_rate`, `.anti_cheat` | none | act on that type of finding (D35, P16): the id of the word rule whose steps it climbs; none (or 0) only reports |
//! | `balance.keep` | [] | players team balance never moves (D44, P19), by their player IDs: a list, or IDs separated by spaces or commas |
//! | `balance.keep_rank` | "admin" | the lowest rank team balance never moves: that rank and above (decided 22 December 2026) |
//!
//! A server's own (scope `server:<id>`): `automod` = `on`, `dry_run` or `off`; `team_balance` (read by the service and
//! handed over: [`super::Vergil::set_team_balance`]). A value that doesn't read is said and its default used.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use crate::command::template_problem;
use crate::ladder::Forget;
use crate::matcher::NameMatch;
use crate::rank::Rank;
use crate::time::{DAY, parse_time};

/// The lines players read, as the Python version wrote them (`automod.py`'s `MESSAGES`). `{notice}` is the
/// Superintendent's call-out heading it; the word itself is never repeated.
pub const MESSAGES: [(&str, &str); 6] = [
    ("chat", "{notice} That isn't allowed here ({detail}): {action}.{next}"),
    ("name", "{notice} Change your name, it isn't allowed here ({detail}). Join again with another one."),
    ("manual", "{notice} {by} gave you a strike ({detail}): {action}{note}.{next}"),
    ("next", " Next time: {next}."),
    ("muted", "{notice} You're still muted ({detail}): {left}."),
    ("public", "{notice} {by} caught {tag} ({detail})."),
];

/// Vergil on one server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It watches chat and names, and acts.
    On,
    /// It watches, and only records what it would do.
    DryRun,
    /// It doesn't watch this server's chat or names. Mutes and bans already decided still follow players there.
    Off,
}

impl Mode {
    /// From a setting's word.
    pub fn parse(word: &str) -> Option<Mode> {
        match word.trim().to_lowercase().as_str() {
            "on" | "true" => Some(Mode::On),
            "dry_run" | "dry run" | "dry-run" => Some(Mode::DryRun),
            "off" | "false" => Some(Mode::Off),
            _ => None,
        }
    }

    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            Mode::On => "on",
            Mode::DryRun => "dry_run",
            Mode::Off => "off",
        }
    }
}

/// Vergil's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Who players read acted, for Vergil's own actions.
    pub name: String,
    /// Vergil watches chat and names at all.
    pub enabled: bool,
    /// All of Huragok holds back, the staff's actions too.
    pub all_dry: bool,
    /// Vergil's own catches are only recorded, unless a server says otherwise.
    pub dry_run: bool,
    /// How long a strike counts.
    pub forget: Forget,
    /// Ranks Vergil never catches.
    pub exempt: Vec<Rank>,
    /// The word rules' words keep names out too.
    pub check_names: bool,
    /// How a word catches a name.
    pub name_match: NameMatch,
    /// The longest kick below an admin gives, seconds.
    pub kick_at_most: u64,
    /// A burst of lines within this is one strike.
    pub cooldown: Duration,
    /// A word split over lines sent within this is caught.
    pub split: Duration,
    /// The lines players read, the host's over the defaults.
    pub messages: HashMap<String, String>,
    /// What commands start with.
    pub prefix: String,
    /// Between uses of a command, per player.
    pub command_cooldown: Duration,
    /// Lines in one reply.
    pub max_reply_lines: usize,
    /// Where Huragok's source is published (`!source`, P45): the original's ([`lore::credits::SOURCE`]) unless the
    /// host set another; empty, it's said not to be published.
    pub source_url: String,
    /// Findings that act (D35, P16), each by the id of the word rule it climbs: off (absent) by default.
    pub act: Vec<(crate::findings::Type, i64)>,
    /// Players team balance never moves (P19's keep list), by their player IDs, lower case.
    pub balance_keep: Vec<String>,
    /// The lowest rank team balance never moves: that rank and above. Admin, as the fixed rule was until a decision
    /// of 22 December 2026 made it a setting.
    pub balance_keep_rank: Rank,
    /// What didn't read, in the host's words.
    pub problems: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            name: "Vergil".to_owned(),
            enabled: true,
            all_dry: false,
            dry_run: false,
            forget: Forget::Never,
            exempt: vec![Rank::Admin, Rank::Faculty, Rank::Host],
            check_names: true,
            name_match: NameMatch::Anywhere,
            kick_at_most: DAY,
            cooldown: Duration::from_secs(10),
            split: Duration::from_secs(10),
            messages: MESSAGES.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            prefix: "!".to_owned(),
            command_cooldown: Duration::from_secs(3),
            max_reply_lines: 8,
            source_url: lore::credits::SOURCE.to_owned(),
            act: Vec::new(),
            balance_keep: Vec::new(),
            balance_keep_rank: Rank::Admin,
            problems: Vec::new(),
        }
    }
}

fn wrong(key: &str, value: &Value, wanted: &str) -> String {
    format!("the setting {key} = {value} isn't {wanted}; its default is used")
}

impl Settings {
    /// Every key of Huragok's own scope these settings read (the table above): `huragok setting` and the window refuse
    /// any other key the service doesn't read either.
    pub const KEYS: &[&str] = &[
        "dry_run",
        "automod.enabled",
        "automod.dry_run",
        "automod.name",
        "automod.forget_after_days",
        "automod.exempt_roles",
        "automod.check_names",
        "automod.name_match",
        "automod.moderators_kick_at_most",
        "automod.cooldown_seconds",
        "automod.split_seconds",
        "automod.messages",
        "commands.prefix",
        "commands.cooldown_seconds",
        "commands.max_reply_lines",
        "source.url",
        "findings.act.kick_votes",
        "findings.act.kill_burst",
        "findings.act.kill_rate",
        "findings.act.anti_cheat",
        "balance.keep",
        "balance.keep_rank",
    ];

    /// From Huragok's own rows (`key`, JSON `value`).
    pub fn from_rows(rows: &[(String, String)]) -> Settings {
        let mut s = Settings::default();
        let mut problems = Vec::new();
        for (key, text) in rows {
            let Ok(value) = serde_json::from_str::<Value>(text) else {
                if key.starts_with("automod.") || key.starts_with("commands.") || key.starts_with("findings.") || key == "dry_run" || key == "source.url" || key == "balance.keep" || key == "balance.keep_rank" {
                    problems.push(format!("the setting {key} isn't JSON ({text:.40}); its default is used"));
                }
                continue;
            };
            let p = &mut problems;
            let flag = |p: &mut Vec<String>, value: &Value| -> Option<bool> {
                let flag = value.as_bool();
                if flag.is_none() {
                    p.push(wrong(key, value, "true or false"));
                }
                flag
            };
            let seconds = |p: &mut Vec<String>, value: &Value| -> Option<Duration> {
                let n = value.as_f64().filter(|n| *n >= 0.0 && n.is_finite());
                if n.is_none() {
                    p.push(wrong(key, value, "a number of seconds"));
                }
                n.map(Duration::from_secs_f64)
            };
            match key.as_str() {
                "dry_run" => s.all_dry = flag(p, &value).unwrap_or(s.all_dry),
                "automod.enabled" => s.enabled = flag(p, &value).unwrap_or(s.enabled),
                "automod.dry_run" => s.dry_run = flag(p, &value).unwrap_or(s.dry_run),
                "automod.name" => match value.as_str().map(str::trim) {
                    Some(name) if !name.is_empty() => s.name = name.to_owned(),
                    _ => p.push(wrong(key, &value, "a name")),
                },
                "automod.forget_after_days" => match value.as_u64().and_then(|d| u32::try_from(d).ok()) {
                    Some(days) => s.forget = Forget::after_days(days),
                    None => p.push(wrong(key, &value, "a whole number of days")),
                },
                "automod.exempt_roles" => match value.as_array() {
                    Some(items) => {
                        let ranks: Option<Vec<Rank>> = items.iter().map(|v| v.as_str().and_then(Rank::parse)).collect();
                        match ranks {
                            // The host sits above faculty (D24): exempt wherever faculty are
                            Some(mut ranks) => {
                                if ranks.contains(&Rank::Faculty) && !ranks.contains(&Rank::Host) {
                                    ranks.push(Rank::Host);
                                }
                                s.exempt = ranks;
                            }
                            None => p.push(wrong(key, &value, "a list of ranks")),
                        }
                    }
                    None => p.push(wrong(key, &value, "a list of ranks")),
                },
                "automod.check_names" => s.check_names = flag(p, &value).unwrap_or(s.check_names),
                "automod.name_match" => match value.as_str().and_then(NameMatch::parse) {
                    Some(how) => s.name_match = how,
                    None => p.push(wrong(key, &value, "anywhere or words")),
                },
                "automod.moderators_kick_at_most" => match value.as_str().map(parse_time) {
                    Some(Ok(t)) => s.kick_at_most = t,
                    // A typo doesn't hand moderators the longest kick there is: still 1 day
                    _ => p.push(wrong(key, &value, "a time like 1d (a moderator's kick stays at 1 day at most)")),
                },
                "automod.cooldown_seconds" => s.cooldown = seconds(p, &value).unwrap_or(s.cooldown),
                "automod.split_seconds" => s.split = seconds(p, &value).unwrap_or(s.split),
                "automod.messages" => match value.as_object() {
                    Some(map) => {
                        for (name, template) in map {
                            let Some(template) = template.as_str() else { continue };
                            if !MESSAGES.iter().any(|(k, _)| k == name) {
                                p.push(format!("automod.messages: there's no message called {name}"));
                            } else if let Some(why) = template_problem(template) {
                                p.push(format!("automod.messages.{name}: {why}; the default is used"));
                            } else {
                                s.messages.insert(name.clone(), template.to_owned());
                            }
                        }
                    }
                    None => p.push(wrong(key, &value, "a table of messages")),
                },
                "commands.prefix" => match value.as_str() {
                    Some(prefix) if !prefix.is_empty() && !prefix.starts_with('/') && !prefix.chars().any(char::is_whitespace) => {
                        s.prefix = prefix.to_owned()
                    }
                    _ => p.push(wrong(key, &value, "a prefix (the game keeps / for itself)")),
                },
                "commands.cooldown_seconds" => s.command_cooldown = seconds(p, &value).unwrap_or(s.command_cooldown),
                "commands.max_reply_lines" => match value.as_u64().filter(|n| *n > 0) {
                    Some(n) => s.max_reply_lines = n as usize,
                    None => p.push(wrong(key, &value, "a number of lines")),
                },
                "source.url" => match value.as_str().map(str::trim) {
                    // A link players read: one line, no spaces (empty: not published yet)
                    Some(url) if !url.chars().any(char::is_whitespace) => s.source_url = url.to_owned(),
                    _ => p.push(wrong(key, &value, "a link with no spaces")),
                },
                "balance.keep" => match keep_list(&value) {
                    Some(ids) => s.balance_keep = ids,
                    None => p.push(wrong(key, &value, "player IDs (64 letters and digits each), as a list or separated by spaces")),
                },
                // A player's rank never keeps everyone: from member up
                "balance.keep_rank" => match value.as_str().and_then(Rank::parse).filter(|rank| *rank >= Rank::Member) {
                    Some(rank) => s.balance_keep_rank = rank,
                    None => p.push(wrong(key, &value, "a rank from member up (member, probationary, moderator, admin, faculty or host)")),
                },
                act if act.starts_with("findings.act.") => {
                    let kind = crate::findings::Type::parse(&act["findings.act.".len()..]).filter(|t| t.may_act());
                    match (kind, &value) {
                        // Off: nothing set, none, 0 or false
                        (Some(_), Value::Null | Value::Bool(false)) => {}
                        (Some(_), Value::Number(n)) if n.as_i64() == Some(0) => {}
                        (Some(kind), Value::Number(n)) if n.as_i64().is_some_and(|id| id > 0) => {
                            s.act.retain(|(t, _)| *t != kind);
                            s.act.push((kind, n.as_i64().unwrap_or(0)));
                        }
                        (Some(_), _) => p.push(wrong(key, &value, "a word rule's id (none or 0: report only)")),
                        (None, _) => {}
                    }
                }
                _ => {}
            }
        }
        s.problems = problems;
        s
    }

    /// The word rule a type of finding acts through (D35, P16), if it acts.
    pub fn acts_through(&self, kind: crate::findings::Type) -> Option<i64> {
        self.act.iter().find(|(t, _)| *t == kind).map(|(_, rule)| *rule)
    }

    /// A message, filled in.
    pub fn message(&self, name: &str, values: &[(&str, &str)]) -> String {
        let template = self.messages.get(name).map(String::as_str).unwrap_or_default();
        crate::command::fill(template, values)
    }
}

/// The keep list as it's stored: a list of player IDs, or IDs in one text separated by spaces or commas (as the
/// window's text field writes it). `None` when any of it isn't a player ID.
fn keep_list(value: &Value) -> Option<Vec<String>> {
    let words: Vec<String> = match value {
        Value::Array(items) => items.iter().map(|v| v.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?,
        Value::String(text) => text.split(|c: char| c == ',' || c.is_whitespace()).map(str::to_owned).collect(),
        Value::Null => Vec::new(),
        _ => return None,
    };
    let ids: Vec<String> = words.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
    ids.iter().all(|id| crate::tag::is_player_id(id)).then_some(ids)
}

/// A server's own mode, from its rows: `None` when it has none (Vergil's own setting applies).
pub fn server_mode(rows: &[(String, String)]) -> Option<Mode> {
    rows.iter()
        .find(|(key, _)| key == "automod")
        .and_then(|(_, text)| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| match value {
            Value::String(word) => Mode::parse(&word),
            Value::Bool(on) => Some(if on { Mode::On } else { Mode::Off }),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn a_moderators_kick_limit_is_a_setting_and_one_that_doesnt_read_is_still_a_limit() {
        assert_eq!(Settings::default().kick_at_most, DAY);
        assert_eq!(Settings::from_rows(&rows(&[("automod.moderators_kick_at_most", "\"3d\"")])).kick_at_most, 3 * DAY);
        let typo = Settings::from_rows(&rows(&[("automod.moderators_kick_at_most", "\"three days\"")]));
        assert_eq!(typo.kick_at_most, DAY, "a typo doesn't hand moderators the longest kick there is");
        assert_eq!(typo.problems.len(), 1);
    }

    #[test]
    fn each_key_reads_its_table_and_name_and_a_servers_own_mode_is_its_own() {
        let s = Settings::from_rows(&rows(&[
            ("dry_run", "true"),
            ("automod.forget_after_days", "30"),
            ("automod.exempt_roles", r#"["faculty"]"#),
            ("automod.name_match", r#""words""#),
            ("commands.prefix", r#""?""#),
            ("restarts.backoff_seconds", "[1]"), // someone else's
        ]));
        assert!(s.all_dry && s.forget == Forget::after_days(30) && s.exempt == [Rank::Faculty, Rank::Host], "the host is exempt wherever faculty are");
        assert_eq!((s.name_match, s.prefix.as_str()), (NameMatch::Words, "?"));
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(Settings::from_rows(&rows(&[("commands.prefix", r#""/""#)])).prefix, "!", "the game keeps / for itself");
        assert_eq!(server_mode(&rows(&[("automod", r#""dry_run""#)])), Some(Mode::DryRun));
        assert_eq!(server_mode(&rows(&[("autostart", "false")])), None);
    }

    #[test]
    fn a_finding_acts_only_through_a_rule_named_by_its_id_and_each_is_off_by_default() {
        use crate::findings::Type;
        let off = Settings::default();
        assert!(Type::ALL.iter().all(|t| off.acts_through(*t).is_none()), "each off by default (D35)");
        let s = Settings::from_rows(&rows(&[("findings.act.anti_cheat", "7"), ("findings.act.kill_rate", "0"), ("findings.act.kick_votes", "null")]));
        assert_eq!((s.acts_through(Type::AntiCheat), s.acts_through(Type::KillRate), s.acts_through(Type::KickVotes)), (Some(7), None, None));
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        // A call or an accusation never acts: no such key is read
        let s = Settings::from_rows(&rows(&[("findings.act.call", "3"), ("findings.act.accusation", "3")]));
        assert!(s.acts_through(Type::Call).is_none() && s.acts_through(Type::Accusation).is_none());
        assert!(!Settings::KEYS.contains(&"findings.act.call") && !Settings::KEYS.contains(&"findings.act.accusation"));
        let s = Settings::from_rows(&rows(&[("findings.act.kill_burst", "\"slurs\"")]));
        assert_eq!((s.acts_through(Type::KillBurst), s.problems.len()), (None, 1), "a rule's name isn't its id");
    }

    #[test]
    fn the_keep_list_is_player_ids_as_a_list_or_one_text() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let s = Settings::from_rows(&rows(&[("balance.keep", &format!(r#"["{a}"]"#))]));
        assert_eq!((s.balance_keep.clone(), s.problems.len()), (vec![a.clone()], 0));
        let s = Settings::from_rows(&rows(&[("balance.keep", &format!(r#""{a}, {b}""#))]));
        assert_eq!(s.balance_keep, vec![a.clone(), "b".repeat(64)], "the window's text, any case");
        let s = Settings::from_rows(&rows(&[("balance.keep", r#""Bravo""#)]));
        assert!(s.balance_keep.is_empty() && s.problems.len() == 1, "a name isn't an ID: names change");
        assert!(Settings::default().balance_keep.is_empty());
    }

    #[test]
    fn the_rank_team_balance_never_moves_is_admin_unless_set() {
        // Decided 22 December 2026: a setting, admin by default (the fixed rule before)
        assert_eq!(Settings::default().balance_keep_rank, Rank::Admin);
        let s = Settings::from_rows(&rows(&[("balance.keep_rank", r#""moderator""#)]));
        assert_eq!((s.balance_keep_rank, s.problems.len()), (Rank::Moderator, 0));
        for wrong in [r#""player""#, r#""everyone""#, r#""boss""#, "3"] {
            let s = Settings::from_rows(&rows(&[("balance.keep_rank", wrong)]));
            assert_eq!((s.balance_keep_rank, s.problems.len()), (Rank::Admin, 1), "{wrong}: its default kept, said");
        }
    }

    #[test]
    fn every_key_listed_is_one_these_settings_read() {
        // `huragok setting` refuses a key nothing reads: each one listed takes a value that isn't one of its kind as a
        // problem, so it's read
        for key in Settings::KEYS {
            let read = Settings::from_rows(&rows(&[(key, "[[[]]]")]));
            assert_eq!(read.problems.len(), 1, "{key}: {:?}", read.problems);
        }
        assert!(Settings::from_rows(&rows(&[("automod.frobnicate", "[[[]]]")])).problems.is_empty(), "a key it doesn't read is left alone");
    }
}
