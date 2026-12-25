//! The in-game commands: what each is called, what it takes, who may use it by default, and how a line of chat is
//! read as one (the Python version's `router.py` and the `@command` declarations).
//!
//! Players type `!name` in game chat (the game keeps lines starting with `/` for itself). Those lines are chat that
//! everyone in the channel reads; replies go back privately (`tell`). Who may run what comes from ranks tied to player
//! IDs, never names: `command_ranks` sets a command's rank or switches it `off` (faculty included), over the defaults
//! here. A probationary moderator runs the looking commands as a moderator does, and an acting one as a request a
//! moderator or admin confirms.
//!
//! Dropped with the redesign (B3, anything that changes what plays): `!map`, `!mode`, `!load`, `!nextmap`, `!endgame`,
//! `!endround`, `!teamcount`, `!startvote`, `!maxping`, `!servername` and `!reload` (console pass-throughs); `!banall`
//! (every ban a server's own list holds is taken in by itself, C1); `!togglechat` was never built (as decided:
//! chat off would hide the command that brings it back). Three pass-throughs stay, decided 1 December 2026
//! (in regular use): `!say`, `!cancelvote` and `!passvote`.
//!
//! **Back with the ONI RCON package** (D32, D45-D47; `design/commands.md`): `!shuffle` and `!team` (team moves are
//! allowed again, D32), and the staff commands `!savegame`, `!cancelrestart` and `!sayall` (C3, C4, C8); `!source` for
//! everyone (P45). C5 and C6 (`!vpnallow`, `!vpnrevoke`, `!checkip`) came with E5 and C7 (`!clearfindings`) with E6,
//! never typed in game ([`NOT_IN_GAME`]); C2 (`!balance`, balance once) with team balance in E7. A command decided
//! before it's built gets its rank and its place here at once, marked [`Spec::later`].
//!
//! **The ranks are the rank review's** (3 December 2026): `design/commands.md`'s table is the list, and a test
//! holds the two to each other. A new command not given a rank at once defaults to faculty, so nobody who shouldn't
//! have it gets it by accident: it's faculty only until the host gives it a rank (D45).

use crate::rank::Rank;

/// One command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// What's typed after the prefix.
    pub name: &'static str,
    /// What follows it.
    pub usage: &'static str,
    /// What it does, in a few words.
    pub help: &'static str,
    /// Who may use it, unless `command_ranks` says otherwise.
    pub rank: Rank,
    /// It acts on a player: a probationary moderator's becomes a request.
    pub acts: bool,
    /// Not built yet: what it's built with (`"team balance (E7)"`). It has its rank already (D45), but isn't offered:
    /// typed, it's unknown; `!help` and Discord leave it out.
    pub later: Option<&'static str>,
}

const fn spec(name: &'static str, usage: &'static str, help: &'static str, rank: Rank, acts: bool) -> Spec {
    Spec { name, usage, help, rank, acts, later: None }
}

/// The teams a player can be moved to, as Project Reclaimer 0.10.12's `team <player> <red … pink>` takes them.
pub const TEAMS: [&str; 8] = ["red", "blue", "green", "orange", "purple", "gold", "brown", "pink"];

/// Every command, in the order `!help` lists them.
pub const COMMANDS: &[Spec] = &[
    spec("help", "[command]", "What you can type here", Rank::Player, false),
    spec("strikes", "[player]", "Your strikes (moderators: anyone's)", Rank::Player, false),
    spec("respawn", "[player] [reason]", "Stuck? Respawn yourself (a team game, during a round); admins name a player to respawn them", Rank::Player, false),
    spec("stats", "[player]", "Your record on these servers, or another player's, from every game reported", Rank::Player, false),
    spec("season", "[number]", "The season running now, and Red against Blue in it; or a past season's, by its number", Rank::Player, false),
    spec("newseason", "[name] [length, e.g. 30d]", "End the season running, if any, and start the next: for good, or for a time", Rank::Faculty, false),
    spec("endseason", "", "End the season running now", Rank::Faculty, false),
    spec("players", "[name | server | all | team:red | tag:LZ | server:alpha | id:1a2b]", "Who's on, with #numbers and player IDs; @numbers for those on other servers; a name a typo away is found too", Rank::Moderator, false),
    spec("whois", "<player | player ID>", "A player's record: names, where they are, mutes, kicks, bans, warnings and strikes", Rank::Moderator, false),
    spec("said", "<player> [lines]", "The last lines a player typed in chat, on any server (kept 30 days)", Rank::Moderator, false),
    spec("warn", "<player> [reason]", "A private warning, recorded", Rank::Moderator, true),
    spec("mute", "<player> [time] [reason]", "Nobody hears their voice or reads their chat, on every server, e.g. !mute Bravo 30m spam; a mute on one already on adds its time; someone who left is muted as they join", Rank::Moderator, true),
    spec("shadowmute", "<player> [time] [reason]", "A shadow mute: they aren't told, and what they say looks sent to them, but nobody else hears or reads it, on every server, e.g. !shadowmute Bravo 30m spam", Rank::Moderator, true),
    spec("unmute", "<player | player ID>", "Lift a mute, on every server, also for someone who left", Rank::Moderator, true),
    spec("mutes", "", "Who's muted; @numbers for !unmute", Rank::Moderator, false),
    spec("kick", "<player> [time] [reason]", "Remove them from every server: kept out 10, 30, 60, then 120 minutes, or for the time you give, e.g. !kick Bravo 7d cheating; perm is a ban", Rank::Moderator, true),
    spec("kicks", "", "Who's kept off by a kick now; @numbers for !pardon", Rank::Moderator, false),
    spec("pardon", "<@number | player | player ID>", "Let a kicked player back on every server now", Rank::Moderator, true),
    spec("ban", "<player | player ID> [time | perm] [reason]", "Ban them from every server; no time means for good, and a time makes it a kick that long", Rank::Admin, true),
    spec("unban", "<@number | player | player ID | IP>", "Lift a ban on every server; in game, an address by its @number from !bans", Rank::Admin, false),
    spec("bans", "[name]", "The bans in force, newest first, with who and why; @numbers for !unban", Rank::Admin, false),
    spec("strike", "<player> <list | name> [note]", "Give a strike on a word list (for what's said in voice, say): it acts on every server; 'name' bans their name, at !banname's rank", Rank::Moderator, true),
    spec("pardonplayer", "<player | player ID> [list | all] [reason]", "Clear someone's strikes, and lift what they did (a mute, kick or ban, on every server)", Rank::Admin, true),
    spec("rules", "[list | word]", "The word lists: each one's name, words and what its strikes do", Rank::Moderator, false),
    spec("banword", "<words> <list> | <words> | [mutes] | [shadow mutes] | [kicks] | [ban] | <name>", "Add words to a word list (!banword badword slurs), or make a new list: words | mutes | shadow mutes | kicks | ban | name", Rank::Admin, false),
    spec("unbanword", "<words> [| list] | | <list>", "Take words off the word lists (a list left with no words goes too), or | <list> the whole list", Rank::Admin, false),
    spec("changebanword", "<list | word> | [mutes] | [shadow mutes] | [kicks] | [ban]", "New steps for a word list: its mutes, shadow mutes, kicks and ban, as !banword takes them", Rank::Admin, false),
    spec("banname", "<player | name>", "Ban a name: whoever uses it is kicked as they join, until they change it", Rank::Admin, false),
    spec("unbanname", "<@number | name>", "Take a name off the banned names", Rank::Admin, false),
    spec("bannames", "[text]", "The banned names; @numbers for !unbanname", Rank::Moderator, false),
    spec("novote", "<player> [time | perm] [reason]", "They can't call votes (any vote they call is cancelled at once), e.g. !novote Bravo 10m spamming votes; no time means until !allowvote", Rank::Moderator, true),
    spec("allowvote", "<player | @number>", "Give a player their votes back after !novote", Rank::Moderator, true),
    spec("novotes", "", "Who can't call votes now; @numbers for !allowvote", Rank::Moderator, false),
    spec("passvote", "", "Pass the vote under way on this server", Rank::Admin, false),
    spec("cancelvote", "", "End the vote under way on this server with no result", Rank::Admin, false),
    spec("promote", "<player>", "One step up the ranks: player, member, probationary moderator, moderator, admin (up to the rank below yours)", Rank::Moderator, true),
    spec("demote", "<player>", "One step down the ranks: an admin becomes a moderator, a moderator a probationary moderator, then a member, a member a player", Rank::Moderator, true),
    spec("admin", "[list | add <player> | remove <player>]", "The admins: add makes a player one on every server, remove makes them a moderator", Rank::Faculty, false),
    spec("roles", "", "Who has which rank: faculty, admins, moderators, probationary moderators, members", Rank::Moderator, false),
    spec("requests", "", "The probationary moderators' requests waiting: !confirm or !deny each", Rank::Moderator, false),
    spec("confirm", "<number> [command and its words, to do that instead]", "Confirm a probationary moderator's request: it happens now, as yours", Rank::Moderator, false),
    spec("deny", "<number> [why]", "Turn down a probationary moderator's request (they're told why)", Rank::Moderator, false),
    spec("say", "<text>", "A [Server] line for everyone on this server", Rank::Admin, false),
    spec("restartserver", "[time | gameover | off] [reason]", "Restart this server, after the usual countdown for anyone on; a time first (7m) counts down that long, gameover waits for this game to end; off calls it off, as !cancelrestart does", Rank::Admin, false),
    spec("toggleglobal", "[on | off] [time]", "Global voice (V, everyone hears) on or off on this server; with a time (10m, 2h) it switches back once that's up", Rank::Admin, false),
    spec("toggleteam", "[on | off] [time]", "Team voice (B, teammates hear) on or off on this server; with a time it switches back once that's up", Rank::Admin, false),
    spec("toggleproxy", "[on | off] [time]", "Proximity voice (N, players nearby hear) on or off on this server; with a time it switches back once that's up", Rank::Admin, false),
    spec("togglevoice", "", "All voice chat off on this server for 10 minutes, then back on by itself; typed again, back on now", Rank::Admin, false),
    // The ONI RCON package's (D32, D45, D46), at the ranks given them 2026-12-03 (design/commands.md's table);
    // `!source` for everyone (P45); the four never typed in game still faculty only
    spec("shuffle", "", "Deal the players on this server onto its teams again, at random (Project Reclaimer's own shuffle)", Rank::Moderator, false),
    spec("team", "<player> <red | blue | green | orange | purple | gold | brown | pink>", "Move a player to a team, wherever they're on", Rank::Moderator, true),
    spec("savegame", "", "Save this server's game now, as a restart does first (with restore_state on, it carries on from there)", Rank::Admin, false),
    spec("cancelrestart", "", "Call off this server's restart: the countdown, or the one planned after this game", Rank::Admin, false),
    spec("sayall", "<text>", "A [Server] line for everyone on every server", Rank::Admin, false),
    spec("source", "", "Where Huragok's source is, and its licence", Rank::Player, false),
    spec("balance", "", "Even this server's teams once, a player at a time (not Reclaimer's own balance by skill): at once on a gap of 2, from the biggest team to the smallest, dead players first, as Huragok's team balance does (C2)", Rank::Moderator, false),
    // Decided 22 December 2026: faculty only until the host lowers it (D45)
    spec("keepteam", "<player>", "Team balance never moves them (the keep list); typed again, it may move them again", Rank::Faculty, false),
    spec("vpnallow", "<player | player ID | IP | range> [note]", "Let a player, an address or a range join through the VPN block, on every server (C5)", Rank::Faculty, false),
    spec("vpnrevoke", "<player | player ID | IP | range>", "Take a VPN allowance back, on every server (C5)", Rank::Faculty, false),
    spec("checkip", "<IP>", "Why an address can or can't join: which VPN list it's on, if any, on each server; said only to you (C6)", Rank::Faculty, false),
    spec("clearfindings", "<number | player | all>", "Mark findings seen: one by its number, everything about or by a player, or all (C7)", Rank::Faculty, false),
];

/// One of the Discord bot's own commands or buttons (never typed in game), with its row of `command_ranks` beside the
/// in-game commands' (decided 3 December 2026: "Discord's own commands join the same table").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscordSpec {
    /// Its key in `command_ranks`: what Discord shows, starting with `/` so it never meets an in-game command's name
    /// (those start with a letter).
    pub key: &'static str,
    /// What it is, in a few words.
    pub help: &'static str,
    /// Who may use it unless `command_ranks` says otherwise: the gate it had before it joined the table, so nothing
    /// changed for anyone.
    pub rank: Rank,
}

const fn discord(key: &'static str, help: &'static str, rank: Rank) -> DiscordSpec {
    DiscordSpec { key, help, rank }
}

/// Discord's own, each its own row (D45), in the order the window and `huragok commands` list them after the in-game
/// commands. `/note` and `/flag` take their rank to read and add; removing a note, setting or clearing a flag takes a
/// moderator at least as well (fixed: a probationary moderator looks and adds, never takes away). The four power
/// buttons were one setting (`commands.power_rank`, admin) and a ticket's close another (`tickets.close_rank`,
/// moderator): schema 8 carried an install's own choice into these rows.
pub const DISCORD_OWN: [DiscordSpec; 10] = [
    discord("/note", "Notes on a player: add one, read them (removing one takes a moderator too)", Rank::Probationary),
    discord("/flag", "A player's flags: read them (setting and clearing one take a moderator too)", Rank::Probationary),
    discord("/case", "A case on the ledger, by its number", Rank::Probationary),
    discord("/ticket", "A ticket on a player, opened by hand", Rank::Probationary),
    discord("/ticket-close", "A ticket card's Acknowledge, Close and Dismiss", Rank::Moderator),
    discord("/server-start", "/server's card: Start", Rank::Admin),
    discord("/server-stop", "/server's card: Stop (players warned with a countdown)", Rank::Admin),
    discord("/server-restart", "/server's card: Restart (players warned with a countdown)", Rank::Admin),
    discord("/server-calloff", "/server's card: Call off a countdown or a restart planned", Rank::Admin),
    discord("/server-updates", "/server's card: Check for updates (it only looks)", Rank::Probationary),
];

/// Discord's own command or button with this key (`/note`).
pub fn discord_spec(key: &str) -> Option<&'static DiscordSpec> {
    DISCORD_OWN.iter().find(|spec| spec.key == key)
}

/// A command as people read it: an in-game one with the prefix (`!kick`), Discord's own as it is (`/note`).
pub fn shown_command(prefix: &str, name: &str) -> String {
    if name.starts_with('/') { name.to_owned() } else { format!("{prefix}{name}") }
}

/// Built, but never typed in game (E4's placing, `design/commands.md`): Discord (staff), the window and the terminal.
/// What they name (an address, a player's VPN, who was named to staff) would be read by everyone in chat.
pub const NOT_IN_GAME: [&str; 4] = ["vpnallow", "vpnrevoke", "checkip", "clearfindings"];

/// A command typed another way, kept (decided 3 December 2026): `!restartserver off` is `!cancelrestart`, more
/// easily remembered than an argument of off, and both stay so either is easy to remember. It's that
/// command, its rank too. Anything else is as typed.
pub fn same_as<'a>(word: &'a str, rest: &'a str) -> (&'a str, &'a str) {
    let (first, after) = rest.trim().split_once(char::is_whitespace).unwrap_or((rest.trim(), ""));
    if word == "restartserver" && first.eq_ignore_ascii_case("off") {
        return ("cancelrestart", after.trim());
    }
    (word, rest)
}

/// The command with this name, built.
pub fn find_spec(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|spec| spec.name == name && spec.later.is_none())
}

/// The command with this name, built or not: its rank can be set before it's built (D45).
pub fn any_spec(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}

/// What a probationary moderator runs as a moderator does: looking, never acting.
pub fn looking(name: &str) -> bool {
    matches!(
        name,
        "players" | "whois" | "said" | "kicks" | "mutes" | "rules" | "roles" | "bannames" | "novotes" | "requests"
            | "strikes" | "help" | "bans"
    )
}

/// The server counts these as votes: never a command of Huragok's.
pub const RESERVED: [&str; 2] = ["yes", "no"];

/// `!mute Bravo 30m` -> ("mute", "Bravo 30m"), or `None` if the line isn't a command: the prefix, then a word of
/// letters, digits, `-` or `_` starting with a letter, at most 32.
pub fn parse_command<'a>(text: &'a str, prefix: &str) -> Option<(String, &'a str)> {
    let body = text.strip_prefix(prefix)?;
    let (word, rest) = body.split_once(' ').unwrap_or((body, ""));
    let word = word.to_lowercase();
    let mut chars = word.chars();
    let good = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && word.len() <= 32
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    good.then(|| (word, rest.trim()))
}

/// A template with `{placeholders}` filled in: one it isn't given reads as nothing (a host's own message may use any),
/// `{{` and `}}` are braces. The Python version's `format_map` with a blank default.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    name.push(c);
                }
                if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
                    out.push_str(value);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Why a template can't be used ("" when it can): a lone `{` or `}`, or a placeholder that isn't a word. Checked when
/// the setting is read, so a stray brace is found before it breaks a strike (`automod.py`'s `check_messages`).
pub fn template_problem(template: &str) -> Option<String> {
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
            }
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    name.push(c);
                }
                if !closed || name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Some(format!("'{{{name}' isn't a placeholder: write {{{{ for a brace"));
                }
            }
            '}' => return Some("a lone } : write }} for a brace".to_owned()),
            _ => {}
        }
    }
    None
}

/// The rows of the rank review (`design/commands.md`) under one heading (`### Vergil's in-game commands`): each
/// command as the table names it (`!kick`, `/note`), and its default as written there (`moderator`, `everyone`). For
/// the tests that hold the code's defaults to the review's table.
pub fn ranks_in_table(text: &str, heading: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with('#') {
            inside = line.trim_start_matches('#').trim() == heading;
            continue;
        }
        if !inside || !line.starts_with("| `") {
            continue;
        }
        let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
        let Some(name) = cells.first().and_then(|c| c.strip_prefix('`')).and_then(|c| c.split('`').next()) else { continue };
        if let Some(default) = cells.get(2) {
            rows.push((name.to_owned(), (*default).to_owned()));
        }
    }
    rows
}

#[cfg(test)]
mod the_hosts_table {
    use super::{COMMANDS, ranks_in_table};
    use crate::rank::Rank;

    /// `design/commands.md`, read where the workspace keeps it: the design notes stay in the local repository, so a
    /// published tree has none, and these tests pass empty there.
    fn table() -> Option<String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/commands.md");
        std::fs::read_to_string(path).ok()
    }

    #[test]
    fn every_commands_default_is_the_rank_the_host_gave_it_in_the_table() {
        let Some(table) = table() else { return };
        let rows = ranks_in_table(&table, "Vergil's in-game commands");
        assert!(rows.len() > 40, "the table's rows are read: {rows:?}");
        for (written, default) in &rows {
            let name = written.trim_start_matches('!');
            let spec = COMMANDS.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("the table has {written}, the code doesn't"));
            assert_eq!(Rank::parse(default), Some(spec.rank), "{written}: the table says {default}, the code {}", spec.rank.word());
        }
        for spec in COMMANDS {
            assert!(rows.iter().any(|(w, _)| w.trim_start_matches('!') == spec.name), "!{} isn't in the table", spec.name);
        }
    }

    #[test]
    fn discords_own_rows_are_the_tables_and_never_meet_an_in_game_name() {
        let Some(table) = table() else { return };
        let rows = ranks_in_table(&table, "The bot's own slash commands and buttons, in the same table");
        assert_eq!(rows.len(), super::DISCORD_OWN.len(), "{rows:?}");
        for (written, default) in &rows {
            let spec = super::discord_spec(written).unwrap_or_else(|| panic!("the table has {written}, the code doesn't"));
            assert_eq!(Rank::parse(default), Some(spec.rank), "{written}");
        }
        for spec in super::DISCORD_OWN {
            assert!(spec.key.starts_with('/') && !spec.key.contains(' '), "{}", spec.key);
            assert!(super::any_spec(spec.key).is_none());
        }
    }

    #[test]
    fn the_host_gave_the_new_staff_commands_their_ranks() {
        // The rank review, 3 December 2026
        let rank = |name: &str| COMMANDS.iter().find(|s| s.name == name).map(|s| s.rank);
        for name in ["shuffle", "team", "balance"] {
            assert_eq!(rank(name), Some(Rank::Moderator), "{name}");
        }
        for name in ["savegame", "cancelrestart", "sayall"] {
            assert_eq!(rank(name), Some(Rank::Admin), "{name}");
        }
        // What the host didn't give a rank stays faculty only (D45)
        for name in ["vpnallow", "vpnrevoke", "checkip", "clearfindings"] {
            assert_eq!(rank(name), Some(Rank::Faculty), "{name}");
        }
    }
}
