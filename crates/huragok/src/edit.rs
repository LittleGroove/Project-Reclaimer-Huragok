//! The editing commands (D10: whatever the window edits, the terminal can too): word rules, banned names, a player's
//! rank, notes and flags, a server's own settings, Huragok's own, and where the Discord bot posts. Interval messages
//! are event rules (`crate::event_rules`, with `huragok messages add` as their one shortcut).
//! Each is a request to the running service over the local connection (started first when it isn't running), so it's
//! written once, there, exactly as the window writes it. Anything that removes or lifts asks first in a terminal
//! (`--yes` says yes; with nobody to answer, nothing is done).

use std::io::{BufRead, IsTerminal, Write};

use service::DataFolder;
use service::feed::{Moderation, RuleRow};
use service::ipc::{self, Reply, Request};
use service::say::printable;

use crate::{Args, DONE, FAILED, USAGE, ensure_running};

/// Sends `request` (Huragok started first if it isn't running): its reply, or why there's none (said).
pub(crate) fn ask(data: &DataFolder, args: &Args, request: &Request) -> Result<Reply, u8> {
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{}", printable(&why));
        return Err(FAILED);
    }
    ipc::ask(data, request, ipc::ANSWER_WAIT).map_err(|unanswered| {
        eprintln!("{unanswered}");
        FAILED
    })
}

/// Sends an edit and prints its answer, line by line (what players wrote never reaches the terminal raw).
fn edit(data: &DataFolder, args: &Args, request: Request) -> u8 {
    match ask(data, args, &request) {
        Ok(reply) => {
            for line in reply.message.lines() {
                if reply.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
            }
            if reply.ok { DONE } else { FAILED }
        }
        Err(code) => code,
    }
}

/// A question answered without asking (`--yes`, a choice's own flag, or nobody there to answer): the question, then the
/// answer on a line of its own, indented, so the two never run together (the hands-on takeover test, 24 December 2026:
/// "…and the Python Huragok starts yes (--yes)"). Every question `huragok` answers so says it this way.
pub(crate) fn answered(question: &str, answer: &str) -> String {
    format!("{}\n  {answer}", printable(question))
}

/// Asks before something that removes or lifts: yes or no in a terminal (no on Enter); `--yes` says yes; with nobody
/// to answer, no.
pub(crate) fn sure(args: &Args, question: &str) -> bool {
    if args.yes {
        println!("{}", answered(question, "yes (--yes)"));
        return true;
    }
    if !std::io::stdin().is_terminal() {
        println!("{}", answered(question, "Nobody is here to answer, so nothing was done: run it in a terminal to be asked, or add --yes"));
        return false;
    }
    println!("{}", printable(question));
    print!("  Yes or no [no]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

/// The words after the command's own (`huragok rules add <these…>`), as one text.
fn rest(args: &Args, from: usize) -> String {
    args.words.get(from..).map(|words| words.join(" ")).unwrap_or_default()
}

/// A list given as an option: comma- or newline-separated.
fn list(text: &str) -> Vec<String> {
    text.split([',', '\n']).map(str::trim).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// `yes`/`no` as given to an option.
fn yes_no(option: &str, text: &str) -> Result<bool, String> {
    match text.trim().to_lowercase().as_str() {
        "yes" | "y" | "true" | "on" => Ok(true),
        "no" | "n" | "false" | "off" => Ok(false),
        other => Err(format!("{option} takes yes or no, not \"{other}\"")),
    }
}

/// The moderation lists, as the service has them.
fn lists(data: &DataFolder, args: &Args) -> Result<Moderation, u8> {
    let reply = ask(data, args, &Request::Moderation)?;
    reply.moderation.ok_or_else(|| {
        eprintln!("{}", printable(&reply.message));
        FAILED
    })
}

/// The live rule a name or id means.
fn rule_named<'m>(rules: &'m [RuleRow], text: &str) -> Option<&'m RuleRow> {
    let text = text.trim().to_lowercase();
    rules.iter().find(|rule| rule.id.to_string() == text || rule.name == text)
}

/// `huragok rules [words <rule> | add <name> | edit <rule> | retire <rule> | move <rule> up|down]`.
pub(crate) fn rules(data: &DataFolder, args: &Args) -> u8 {
    let usage = "huragok rules [words <rule>] | rules add <name> --words <w, w> [--steps <steps>] [--names-too yes|no] | rules edit <rule> [--name <name>] [--words <w, w>] [--steps <steps>] [--names-too yes|no] | rules retire <rule> | rules move <rule> up|down";
    let names_too = match args.names_too.as_deref().map(|text| yes_no("--names-too", text)).transpose() {
        Ok(value) => value,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    match args.words.get(1).map(String::as_str) {
        None => {
            let lists = match lists(data, args) {
                Ok(lists) => lists,
                Err(code) => return code,
            };
            if lists.rules.is_empty() {
                println!("No word rules.");
            }
            for rule in &lists.rules {
                let mut notes = vec![format!("{} word{}", rule.words.len(), if rule.words.len() == 1 { "" } else { "s" })];
                if rule.match_names {
                    notes.push("names too".into());
                }
                if rule.strikes > 0 {
                    notes.push(format!("{} strike{}", rule.strikes, if rule.strikes == 1 { "" } else { "s" }));
                }
                println!("{} (rule {}): {} ({})", printable(&rule.name), rule.id, printable(&rule.steps_text), notes.join(", "));
            }
            println!("Its words: `huragok rules words <rule>`");
            DONE
        }
        Some("words") => {
            let lists = match lists(data, args) {
                Ok(lists) => lists,
                Err(code) => return code,
            };
            match rule_named(&lists.rules, &rest(args, 2)) {
                Some(rule) => {
                    println!("{}: {}", printable(&rule.name), printable(&rule.words.join(", ")));
                    DONE
                }
                None => {
                    eprintln!("There's no word rule {} in force.", printable(&rest(args, 2)));
                    FAILED
                }
            }
        }
        Some("add") => {
            let name = rest(args, 2);
            let Some(words) = args.rule_words.as_deref().map(list).filter(|words| !name.trim().is_empty() && !words.is_empty()) else {
                eprintln!("huragok rules add <name> --words <word, word*, *word*, -exception> [--steps \"mute 1d, shadowmute 1d, kick 1h, ban\"] [--names-too yes|no]");
                return USAGE;
            };
            let steps = args.steps.clone().unwrap_or_else(|| "report".into());
            edit(data, args, Request::RuleSave { id: None, name, words, steps, match_names: names_too.unwrap_or(true) })
        }
        Some("edit") => {
            let lists = match lists(data, args) {
                Ok(lists) => lists,
                Err(code) => return code,
            };
            let Some(rule) = rule_named(&lists.rules, &rest(args, 2)) else {
                eprintln!("There's no word rule {} in force.", printable(&rest(args, 2)));
                return FAILED;
            };
            let request = Request::RuleSave {
                id: Some(rule.id),
                name: args.name.clone().unwrap_or_else(|| rule.name.clone()),
                words: args.rule_words.as_deref().map(list).unwrap_or_else(|| rule.words.clone()),
                steps: args.steps.clone().unwrap_or_else(|| rule.steps_text.clone()),
                match_names: names_too.unwrap_or(rule.match_names),
            };
            edit(data, args, request)
        }
        Some("retire") => {
            let lists = match lists(data, args) {
                Ok(lists) => lists,
                Err(code) => return code,
            };
            let Some(rule) = rule_named(&lists.rules, &rest(args, 2)) else {
                eprintln!("There's no word rule {} in force.", printable(&rest(args, 2)));
                return FAILED;
            };
            let kept = match rule.strikes {
                0 => "It has no strikes, so it goes.".to_string(),
                n => format!("Its {n} strike{} stay on the record: it's retired, never deleted.", if n == 1 { "" } else { "s" }),
            };
            if !sure(args, &format!("Take the {} rule off? It stops catching anything. {kept}", rule.name)) {
                return FAILED;
            }
            edit(data, args, Request::RuleRetire { rule: rule.id.to_string() })
        }
        Some("move") => {
            let up = match args.words.last().map(String::as_str) {
                Some("up") if args.words.len() > 3 => true,
                Some("down") if args.words.len() > 3 => false,
                _ => {
                    eprintln!("huragok rules move <rule> up|down");
                    return USAGE;
                }
            };
            let rule = args.words[2..args.words.len() - 1].join(" ");
            edit(data, args, Request::RuleMove { rule, up })
        }
        Some(_) => {
            eprintln!("{usage}");
            USAGE
        }
    }
}

/// `huragok names [ban <name> [--note <text>] | lift <name>]`.
pub(crate) fn names(data: &DataFolder, args: &Args) -> u8 {
    match args.words.get(1).map(String::as_str) {
        None => {
            let lists = match lists(data, args) {
                Ok(lists) => lists,
                Err(code) => return code,
            };
            if lists.names.is_empty() {
                println!("No banned names.");
            }
            for name in &lists.names {
                let note = if name.note.is_empty() { String::new() } else { format!(": {}", name.note) };
                println!("{} (by {}){}", printable(&name.name), printable(&name.by), printable(&note));
            }
            DONE
        }
        Some("ban") if args.words.len() > 2 => edit(data, args, Request::NameBan { name: rest(args, 2), note: args.note.clone().unwrap_or_default() }),
        Some("lift") if args.words.len() > 2 => {
            let name = rest(args, 2);
            if !sure(args, &format!("Lift the banned name {name}? Players may use it again.")) {
                return FAILED;
            }
            edit(data, args, Request::NameLift { name, id: None })
        }
        _ => {
            eprintln!("huragok names [ban <name> [--note <text>] | lift <name>]");
            USAGE
        }
    }
}

/// `huragok rank <player> <rank>`: the rank is the last word. Giving faculty or the host asks an extra confirm
/// (D24), and taking a rank down asks first, as the window does; `--yes` says yes.
pub(crate) fn rank(data: &DataFolder, args: &Args) -> u8 {
    if args.words.len() < 3 {
        eprintln!("huragok rank <player> <player|member|probationary|moderator|admin|faculty|host>");
        return USAGE;
    }
    let rank = args.words[args.words.len() - 1].clone();
    let player = args.words[1..args.words.len() - 1].join(" ");
    let Some(giving) = vergil::Rank::parse(&rank) else {
        return edit(data, args, Request::Rank { player, rank, sure: false }); // the service says why it isn't one
    };
    // What they are now, for the question (someone never seen: the service says so)
    let card = match ask(data, args, &Request::Player { player: player.clone() }) {
        Ok(reply) => reply.player,
        Err(code) => return code,
    };
    let name = card.as_ref().map_or_else(|| player.clone(), |card| card.name.clone());
    let now = card.as_ref().and_then(|card| vergil::Rank::parse(&card.rank)).unwrap_or_default();
    let mut confirmed = false;
    if giving.asks_first() && giving != now {
        let why = vergil::confirm_why(giving);
        let why = format!("{}{}", why[..1].to_uppercase(), &why[1..]);
        if !sure(args, &format!("Make {name} {}? {why}. It changes on every server.", giving.a())) {
            return FAILED;
        }
        confirmed = true;
    } else if giving < now {
        let question = if giving == vergil::Rank::Player {
            format!("Take {name}'s rank away ({})? It changes on every server.", now.said())
        } else {
            format!("Take {name}'s rank down from {} to {}? It changes on every server.", now.said(), giving.said())
        };
        if !sure(args, &question) {
            return FAILED;
        }
    }
    edit(data, args, Request::Rank { player, rank, sure: confirmed })
}

/// `huragok commands [<command> <rank>]`: every command with who may use it now; or one's set (D45). From here it's
/// the host's, who may set any (D47 limits faculty elsewhere).
pub(crate) fn commands(data: &DataFolder, args: &Args) -> u8 {
    match args.words.len() {
        1 => {
            let reply = match ask(data, args, &Request::Commands) {
                Ok(reply) => reply,
                Err(code) => return code,
            };
            if args.json {
                println!("{}", serde_json::to_string_pretty(&reply.commands).unwrap_or_default());
                return DONE;
            }
            println!("{:<15} {:<13} {:<13} what it does", "command", "who now", "its own");
            for row in &reply.commands {
                let mut note = printable(&row.help);
                if let Some(with) = &row.later {
                    note = format!("(built with {}) {note}", printable(with));
                } else if row.bot {
                    note = format!("(the Discord bot's) {note}");
                }
                let changed = if row.changed { "*" } else { "" };
                // Discord's own (`/note`, `/server-stop`) as Discord shows them; the in-game ones with their `!`
                let named = if row.name.starts_with('/') { printable(&row.name) } else { format!("!{}", printable(&row.name)) };
                println!("{named:<15} {:<13} {:<13} {note}", format!("{}{changed}", row.rank), row.default);
            }
            println!("\n* changed from its own. Set one: huragok commands <command> <rank|off|default>");
            DONE
        }
        3 => edit(data, args, Request::CommandRank { command: args.words[1].clone(), rank: args.words[2].clone() }),
        _ => {
            eprintln!("huragok commands [<command> <everyone|member|probationary|moderator|admin|faculty|host|off|default>]");
            USAGE
        }
    }
}

/// `huragok note <player> [--text <text>] | note remove <number>`: with no text, what's kept on them.
pub(crate) fn note(data: &DataFolder, args: &Args) -> u8 {
    match (args.words.get(1).map(String::as_str), args.words.len()) {
        (Some("remove"), 3) => {
            let Ok(id) = args.words[2].parse::<i64>() else {
                eprintln!("huragok note remove <number>");
                return USAGE;
            };
            if !sure(args, &format!("Take note {id} away? It's gone for good.")) {
                return FAILED;
            }
            edit(data, args, Request::NoteRemove { id })
        }
        (None, _) => {
            eprintln!("huragok note <player> [--text <what staff should know>] | note remove <number>");
            USAGE
        }
        _ => {
            let player = rest(args, 1);
            match &args.text {
                Some(text) => edit(data, args, Request::Note { player, text: text.clone() }),
                None => card(data, args, player),
            }
        }
    }
}

/// What's kept on a player: their rank, notes and flags.
fn card(data: &DataFolder, args: &Args, player: String) -> u8 {
    let reply = match ask(data, args, &Request::Player { player }) {
        Ok(reply) => reply,
        Err(code) => return code,
    };
    let Some(card) = reply.player else {
        eprintln!("{}", printable(&reply.message));
        return FAILED;
    };
    let by = if card.rank_by.is_empty() { String::new() } else { format!(" (given by {})", card.rank_by) };
    println!("{} {}: rank {}{}", printable(&card.name), card.player_id, card.rank, printable(&by));
    for note in &card.notes {
        println!("  note {} by {}: {}", note.id, printable(&note.by), printable(&note.text));
    }
    for flag in &card.flags {
        let why = if flag.why.is_empty() { String::new() } else { format!(": {}", flag.why) };
        println!("  flagged {} by {}{}", printable(&flag.flag), printable(&flag.by), printable(&why));
    }
    if card.notes.is_empty() && card.flags.is_empty() {
        println!("  no notes or flags");
    }
    DONE
}

/// `huragok flag <player> <flag> [--reason <why>] [--clear]`: the flag is the last word.
pub(crate) fn flag(data: &DataFolder, args: &Args) -> u8 {
    if args.words.len() < 3 {
        eprintln!("huragok flag <player> <flag> [--reason <why>] [--clear]");
        return USAGE;
    }
    let flag = args.words[args.words.len() - 1].clone();
    let player = args.words[1..args.words.len() - 1].join(" ");
    if args.clear && !sure(args, &format!("Take the {flag} flag off {player}?")) {
        return FAILED;
    }
    edit(data, args, Request::Flag { player, flag, why: args.reason.clone().unwrap_or_default(), clear: args.clear })
}

/// `huragok server set <server> <autostart|daily_restart|priority|team_balance> [<value> | --clear]`.
pub(crate) fn server_set(data: &DataFolder, args: &Args) -> u8 {
    let (Some(server), Some(key)) = (args.words.get(2), args.words.get(3)) else {
        eprintln!("huragok server set <server> autostart|daily_restart|priority|reclaimer_update|mod_update|team_balance [<value> | --clear]   (daily_restart: 04:00 or none; reclaimer_update, mod_update: after_game or when_empty; team_balance: on or off; --clear: Huragok's)");
        return USAGE;
    };
    let value = args.words.get(4..).map(|words| words.join(" ")).filter(|value| !value.trim().is_empty());
    if value.is_none() && !args.clear {
        eprintln!("give it a value, or --clear for Huragok's");
        return USAGE;
    }
    edit(data, args, Request::ServerSetting { server: server.clone(), key: key.clone(), value })
}

/// `huragok settings`: Huragok's own few settings, each with what it means.
pub(crate) fn settings(data: &DataFolder, args: &Args) -> u8 {
    let rows = if service::lock::held(data) {
        match ask(data, args, &Request::Settings) {
            Ok(reply) => reply.settings,
            Err(code) => return code,
        }
    } else {
        match service::store::Store::open(data, false) {
            Ok(store) => service::feed::setting_rows(&store.settings(service::settings::HURAGOK)),
            Err(error) => {
                eprintln!("couldn't open the database {}: {error}", data.database().display());
                return FAILED;
            }
        }
    };
    for row in rows {
        let value = if row.value.is_empty() { "none".to_string() } else { row.value.clone() };
        let changed = if row.set { "" } else { " (its default)" };
        println!("{} = {}{changed}", row.key, printable(&value));
        println!("    {}: {} It takes effect {}.", row.title, row.meaning, row.when);
    }
    println!("`huragok setting <key> <value>` changes one; --clear puts it back to its default.");
    DONE
}

/// `huragok discord feed <server> <channel|off>`, `discord channel <key> <channel|--clear>`, `discord kind <kind>
/// <channel>`: where the bot posts (D22: a server has no feed until its channel is picked).
pub(crate) fn discord(data: &DataFolder, args: &Args) -> Option<u8> {
    let word = |at: usize| args.words.get(at).cloned();
    let request = match args.words.get(1).map(String::as_str)? {
        "feed" => match (word(2), word(3)) {
            (Some(server), Some(channel)) if args.words.len() == 4 => {
                let channel = if channel.eq_ignore_ascii_case("off") { String::new() } else { channel };
                if channel.is_empty() && !sure(args, &format!("Turn {server}'s feed off? Nothing of it is posted in Discord until its channel is picked again.")) {
                    return Some(FAILED);
                }
                Request::DiscordFeed { server, channel }
            }
            _ => {
                eprintln!("huragok discord feed <server> <channel ID | #name | off>");
                return Some(USAGE);
            }
        },
        "channel" => match (word(2), word(3)) {
            (Some(key), channel) if args.words.len() <= 4 && (channel.is_some() || args.clear) => {
                let channel = channel.filter(|_| !args.clear).unwrap_or_default();
                if channel.is_empty() && !sure(args, &format!("Unset the {key} channel? What goes there falls back as it does when it isn't set.")) {
                    return Some(FAILED);
                }
                Request::DiscordChannel { key, channel }
            }
            _ => {
                eprintln!("huragok discord channel <staff|logs|alerts|reports|appeals|huragok-logs|status|info|games|stats> <channel ID | #name> | --clear");
                return Some(USAGE);
            }
        },
        "kind" => match (word(2), word(3)) {
            (Some(kind), Some(channel)) if args.words.len() == 4 => Request::DiscordKind { kind, channel },
            _ => {
                eprintln!("huragok discord kind <kind> <staff|logs|… | channel ID>");
                return Some(USAGE);
            }
        },
        _ => return None,
    };
    Some(edit(data, args, request))
}

/// `huragok setting <key> <value> | --clear` while Huragok runs: through it, so it's in force at once.
pub(crate) fn setting_through_service(data: &DataFolder, args: &Args, key: &str, value: Option<String>) -> u8 {
    edit(data, args, Request::Setting { key: key.to_string(), value })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_answered_without_asking_has_its_answer_on_a_line_of_its_own() {
        // The undo's, as the hands-on takeover test printed it run together (24 December 2026)
        let question = "Give the servers back to the Python Huragok in D:\\Huragok? This Huragok stops (the servers keep running) and the Python Huragok starts.";
        assert_eq!(answered(question, "yes (--yes)"), format!("{question}\n  yes (--yes)"));
        // Nothing a question names reaches the terminal raw
        assert_eq!(answered("Lift x\u{1b}[2J?", "yes (--yes)").lines().count(), 2);
    }
}
