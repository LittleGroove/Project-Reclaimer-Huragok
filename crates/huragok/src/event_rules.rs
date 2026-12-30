//! `huragok event-rules` (E9 stage 6; D10: what the window edits, the terminal can too): the event rules listed and read
//! back, made from a template, a file or lines (`--when`, `--if`, `--then`: `vergil::event_rules::lines`), changed,
//! turned on and off, moved, removed (asked first), and tried on a server (the dry run), then sent once with `--send`.
//! Each is the window's request over the local connection ([`Request::EventRule`]), from here the host's.
//!
//! Its name: `huragok rules` is Vergil's word rules already, so the event rules have their own word (kept,
//! decided 4 December 2026).
//!
//! `huragok messages add` is here too: interval messages are timer rules, and their own editors are retired (decided
//! 4 December 2026), this one shortcut kept.

use service::DataFolder;
use service::ipc::Request;
use service::say::printable;
use vergil::event_rules::{EventRule, Names, Step, lines, templates};
use vergil::{RuleAnswer, RuleEdit, RulesView, ServerShown};

use crate::edit::{ask, sure};
use crate::{Args, DONE, FAILED, USAGE};

/// The usage line, as `huragok help` and a wrong command line say it.
pub(crate) const USAGE_LINE: &str = "huragok event-rules [show <rule> [--json] | templates | add --template <key> [--name <name>] [--channel <#channel>] [--off] | add --file <rule.json> [--off] | add <name> --when <line> [--if <line>]… --then <line>… [--on-servers <names|all>] [--limits <line>] [--off] | edit <rule> [--name <name>] [--when <line>] [--if <line>|none]… [--then <line>]… [--on-servers <names|all>] [--limits <line>] [--channel <#channel>] [--file <rule.json>] | on <rule> | off <rule> | move <rule> up|down | remove <rule> | try <rule> [<server>] [--send] | marks | unmark <number>]";

/// `huragok messages`' usage line.
pub(crate) const MESSAGES_USAGE: &str = "huragok messages add <text> --every <time> [--server <name>]";

/// `--every`'s time in seconds: `30m`, `2h`, `1d`; a bare number is minutes, as a rule's `every 90` is (before, it was
/// seconds here: `--every 90` went every 2 minutes where `--when "every 90"` is every 90; the audit of 7 December
/// 2026, G14).
fn every_seconds(every: &str) -> Result<u64, String> {
    let every = every.trim().to_lowercase();
    match every.parse::<u64>() {
        Ok(minutes) => Ok(minutes.saturating_mul(60)),
        Err(_) => vergil::parse_time(&every).map_err(|error| error.to_string()),
    }
}

/// `huragok messages add <text> --every <time> [--server <name>]`: an interval message written as a timer rule
/// (`vergil::book::interval_added`): added last to the turns of its interval's and server's rule (one with room), or a
/// new rule named as the fold names them, saved through the event rules' own request. Every other word says where
/// interval messages are now.
pub(crate) fn messages(data: &DataFolder, args: &Args) -> u8 {
    if args.words.get(1).map(String::as_str) != Some("add") {
        eprintln!("{MESSAGES_USAGE}");
        eprintln!(
            "Interval messages are event rules: `huragok event-rules` lists them, and shows, changes, turns off and removes each interval's rule (\"Interval messages, every N minutes\")."
        );
        return USAGE;
    }
    let text = args.words.get(2..).map(|w| w.join(" ")).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let (false, Some(every)) = (text.is_empty(), args.every.as_deref()) else {
        eprintln!("{MESSAGES_USAGE}");
        return USAGE;
    };
    let seconds = match every_seconds(every) {
        Ok(seconds) => seconds,
        Err(error) => {
            eprintln!("Not saved: {error}");
            return FAILED;
        }
    };
    let seconds = i64::try_from(seconds).unwrap_or(i64::MAX);
    if seconds < 60 {
        eprintln!("Not saved: an interval message goes once a minute at most, so every 1m or longer.");
        return FAILED;
    }
    if seconds > vergil::book::MESSAGE_EVERY_MOST {
        eprintln!("Not saved: an interval message goes once a week at least, so every 7d or less.");
        return FAILED;
    }
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let server = match args.server.as_deref().map(str::trim).filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("all")) {
        None => None,
        Some(name) => match view.servers.iter().find(|s| s.name.eq_ignore_ascii_case(name)) {
            Some(found) => Some((found.id, found.name.clone())),
            None => {
                let names: Vec<&str> = view.servers.iter().map(|s| s.name.as_str()).collect();
                eprintln!("There's no server called '{name}': {}", printable(&names.join(", ")));
                return FAILED;
            }
        },
    };
    let rules: Vec<EventRule> = view.rules.iter().map(|shown| shown.rule.clone()).collect();
    let rule = match vergil::book::interval_added(&rules, seconds, server, &text) {
        Ok(rule) => rule,
        Err(why) => {
            eprintln!("Not saved: {}.", printable(why.trim_end_matches('.')));
            return FAILED;
        }
    };
    let answer = match request(data, args, RuleEdit::Save { rule }) {
        Ok(answer) => answer,
        Err(code) => return code,
    };
    let code = said(&answer);
    if let Some(id) = answer.saved.filter(|_| answer.ok) {
        println!("Its messages take turns while someone's on: `huragok event-rules show {id}` reads them back.");
    }
    code
}

/// One request, its answer; what's wrong said.
fn request(data: &DataFolder, args: &Args, edit: RuleEdit) -> Result<RuleAnswer, u8> {
    let reply = ask(data, args, &Request::EventRule { edit })?;
    match reply.event_rules {
        Some(answer) => Ok(answer),
        None => {
            eprintln!("{}", printable(&reply.message));
            Err(FAILED)
        }
    }
}

/// The rules as they are.
fn view(data: &DataFolder, args: &Args) -> Result<RulesView, u8> {
    let answer = request(data, args, RuleEdit::List)?;
    answer.view.ok_or_else(|| {
        eprintln!("{}", printable(&answer.message));
        FAILED
    })
}

/// A change's answer, said: its sentence on the right stream, and the exit code.
fn said(answer: &RuleAnswer) -> u8 {
    for line in answer.message.lines() {
        if answer.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
    }
    if answer.ok { DONE } else { FAILED }
}

/// The rule a word means: its number, or its name (any case); several of one name want the number.
fn rule_named(view: &RulesView, text: &str) -> Result<EventRule, String> {
    let text = text.trim();
    if let Ok(id) = text.trim_start_matches('#').parse::<i64>()
        && let Some(found) = view.rules.iter().find(|r| r.rule.id == id)
    {
        return Ok(found.rule.clone());
    }
    let named: Vec<&EventRule> = view.rules.iter().map(|r| &r.rule).filter(|r| r.name.eq_ignore_ascii_case(text)).collect();
    match named.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!("There's no event rule {text}: `huragok event-rules` lists them.")),
        _ => Err(format!("Several event rules are called {text}: name it by its number (`huragok event-rules` lists them).")),
    }
}

/// A channel as typed (`#staff` or its id), as the bot can post in it.
fn channel_of(view: &RulesView, text: &str) -> Result<String, String> {
    let servers = view.server_names();
    let names = Names { servers: &servers, channels: &view.channels };
    match lines::step(&format!("post {}: x", text.trim()), &names) {
        Ok(Step::Post { channel, .. }) if !channel.is_empty() => Ok(channel),
        Ok(_) => Err("--channel needs a channel: #name, one the bot can post in".to_owned()),
        Err(why) => Err(why),
    }
}

fn channels_said(view: &RulesView) -> String {
    if view.channels.is_empty() {
        "The Discord bot can't list a channel it can post in (it's off, or offline): a rule that posts can't be pointed anywhere yet.".to_owned()
    } else {
        format!("The Discord bot can post in: {}", view.channels.iter().map(|(_, name)| format!("#{name}")).collect::<Vec<_>>().join(", "))
    }
}

/// The rule's blocks from `--when`, `--if`, `--then`, `--limits` and `--on-servers`, over `rule` (what isn't given
/// stays). `--if none` takes every condition away.
fn with_lines(mut rule: EventRule, args: &Args, view: &RulesView) -> Result<EventRule, String> {
    let servers = view.server_names();
    let names = Names { servers: &servers, channels: &view.channels };
    if let Some(when) = &args.when {
        let when = lines::trigger(when).map_err(|why| format!("--when: {why}"))?;
        if when.kind() != rule.when.kind() {
            (rule.cooldown, rule.per_hour) = when.default_limits();
        }
        rule.when = when;
    }
    if !args.if_lines.is_empty() {
        rule.only_if = lines::conditions(&args.if_lines.join("\n"), &names)?;
    }
    if !args.then_lines.is_empty() {
        // `--then "otherwise: …"` lines are its OTHERWISE steps
        let kept = rule.then.iter().chain(&rule.otherwise).find_map(|s| if let Step::Post { channel, .. } = s { Some(channel.clone()) } else { None }).unwrap_or_default();
        let (mut then, mut otherwise) = lines::then_and_otherwise(&args.then_lines.join("\n"), &names)?;
        for step in then.iter_mut().chain(otherwise.iter_mut()) {
            if let Step::Post { channel, .. } = step
                && channel.is_empty()
            {
                channel.clone_from(&kept);
            }
        }
        rule.then = then;
        rule.otherwise = otherwise;
    }
    if let Some(limits) = &args.limits {
        lines::limits(limits, &mut rule).map_err(|why| format!("--limits: {why}"))?;
    }
    if let Some(on) = &args.on_servers {
        rule.servers = lines::servers(on, &names).map_err(|why| format!("--on-servers: {why}"))?;
    }
    if let Some(channel) = &args.channel {
        // THEN's posts and OTHERWISE's (the editors' audit, 29 December 2026: OTHERWISE's were left with none)
        rule = templates::with_channel(rule, Some(&channel_of(view, channel)?));
    }
    Ok(rule)
}

/// A line as `show` prints it for `edit`, so it pastes back into the shell whole: in double quotes, or where it holds
/// what a shell reads inside them (`"`, `$`, a backtick, `\`, `!`), in single quotes as PowerShell takes them on
/// Windows and a POSIX shell elsewhere (the editors' audit, 29 December 2026: `name_is O"Brien` was printed as
/// `"name_is O"Brien"`).
fn shell_quoted(line: &str) -> String {
    let line = printable(line);
    if !line.contains(['"', '$', '`', '\\', '!']) {
        return format!("\"{line}\"");
    }
    if cfg!(windows) { format!("'{}'", line.replace('\'', "''")) } else { format!("'{}'", line.replace('\'', "'\\''")) }
}

/// A mark as `marks` lists it: its number, whom it's on and about, where, and how long it has left.
fn mark_said(n: usize, mark: &vergil::MarkShown, names: &Names<'_>) -> String {
    let about = if mark.about.is_empty() { String::new() } else { format!(" about {}", printable(&mark.about_name)) };
    let place = if mark.server == 0 { "every server".to_owned() } else { printable(&names.server(mark.server)) };
    format!("{:>3}. {} on {}{about}, {place}, {}", n + 1, printable(&mark.mark), printable(&mark.player_name), left_said(mark.left))
}

/// What `try` names: the rule (its words), then the server last, when one is named; a rule whose own name ends in a
/// server's name is still found (the editors' audit, 29 December 2026: `try Hello Alpha` looked for a rule "Hello"). With
/// no server named, the one whose console is connected. Else why not, and the exit code.
fn rule_and_server(view: &RulesView, words: &[String]) -> Result<(EventRule, ServerShown), (u8, String)> {
    let server_named = |name: &str| view.servers.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim()));
    // What's wrong with the words before a server named, said if no rule has all the words for its name either
    let mut wrong = None;
    for at in (1..words.len()).rev() {
        if let Some(server) = server_named(&words[at..].join(" ")) {
            match rule_named(view, &words[..at].join(" ")) {
                Ok(rule) => return Ok((rule, server.clone())),
                Err(why) => {
                    wrong.get_or_insert(why);
                }
            }
        }
    }
    let rule = rule_named(view, &words.join(" ")).map_err(|why| (FAILED, wrong.unwrap_or(why)))?;
    let up: Vec<_> = view.servers.iter().filter(|s| s.up).collect();
    match up.as_slice() {
        [one] => Ok((rule, (*one).clone())),
        [] => Err((FAILED, "A dry run needs a server whose console is connected, and none is.".to_owned())),
        _ => Err((USAGE, format!("Name the server to try it on: {}", up.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))),
    }
}

/// A rule read from a file: the JSON `huragok event-rules show <rule> --json` writes.
fn from_file(path: &str) -> Result<EventRule, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("couldn't read {path}: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("{path} isn't a rule Huragok can read: {error}"))
}

/// `huragok event-rules …`.
pub(crate) fn event_rules(data: &DataFolder, args: &Args) -> u8 {
    let word = |at: usize| args.words.get(at).map(String::as_str);
    let rest = |from: usize| args.words.get(from..).map(|w| w.join(" ")).unwrap_or_default();
    match word(1) {
        None => list(data, args),
        Some("templates") => {
            for template in &templates::TEMPLATES {
                let posts = if template.posts() { " Posts to Discord: add it with --channel." } else { "" };
                println!("{:<22} {}", template.key, templates::label(template));
                println!("{:<22} {}{posts}", "", template.about);
            }
            println!("\nAdd one: huragok event-rules add --template <key> (then change it with edit, or in the window)");
            DONE
        }
        Some("show") if args.words.len() > 2 => show(data, args, &rest(2)),
        Some("add") => add(data, args, &rest(2)),
        Some("edit") if args.words.len() > 2 => edit(data, args, &rest(2)),
        Some(how @ ("on" | "off")) if args.words.len() > 2 => {
            let view = match view(data, args) {
                Ok(view) => view,
                Err(code) => return code,
            };
            match rule_named(&view, &rest(2)) {
                Ok(rule) => request(data, args, RuleEdit::Switch { rule: rule.id, on: how == "on" }).map_or_else(|code| code, |a| said(&a)),
                Err(why) => {
                    eprintln!("{}", printable(&why));
                    FAILED
                }
            }
        }
        Some("move") if args.words.len() > 3 && matches!(args.words.last().map(String::as_str), Some("up" | "down")) => {
            let up = args.words.last().is_some_and(|w| w == "up");
            let name = args.words[2..args.words.len() - 1].join(" ");
            let view = match view(data, args) {
                Ok(view) => view,
                Err(code) => return code,
            };
            match rule_named(&view, &name) {
                Ok(rule) => request(data, args, RuleEdit::Move { rule: rule.id, up }).map_or_else(|code| code, |a| said(&a)),
                Err(why) => {
                    eprintln!("{}", printable(&why));
                    FAILED
                }
            }
        }
        Some("remove") if args.words.len() > 2 => {
            let view = match view(data, args) {
                Ok(view) => view,
                Err(code) => return code,
            };
            let rule = match rule_named(&view, &rest(2)) {
                Ok(rule) => rule,
                Err(why) => {
                    eprintln!("{}", printable(&why));
                    return FAILED;
                }
            };
            let question = format!("Remove “{}”? It's gone for good; what it did stays in its runs for 30 days (`huragok event-rules off` keeps it).", rule.name);
            if !sure(args, &question) {
                return FAILED;
            }
            request(data, args, RuleEdit::Remove { rule: rule.id }).map_or_else(|code| code, |a| said(&a))
        }
        Some("try") if args.words.len() > 2 => try_it(data, args),
        Some("marks") if args.words.len() == 2 => marks(data, args),
        Some("unmark") if args.words.len() == 3 => unmark(data, args, &rest(2)),
        _ => {
            eprintln!("{USAGE_LINE}");
            USAGE
        }
    }
}

/// A mark's time left in words: "12 minutes", "for good".
fn left_said(left: Option<i64>) -> String {
    left.map_or_else(|| "for good".to_owned(), |s| format!("{} left", vergil::describe_time(u64::try_from(s).unwrap_or(0).max(1))))
}

/// `huragok event-rules marks`: the rules' marks (numbered, for `unmark`), whom each is on and about, where, and how
/// long it has left; then the counters.
fn marks(data: &DataFolder, args: &Args) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let servers = view.server_names();
    let names = Names { servers: &servers, channels: &view.channels };
    if view.marks.is_empty() {
        println!("No marks: the rules' mark steps put them on.");
    }
    for (n, mark) in view.marks.iter().enumerate() {
        println!("{}", mark_said(n, mark, &names));
    }
    if view.marks_kept > view.marks.len() {
        println!("     and {} more", view.marks_kept - view.marks.len());
    }
    if !view.counters.is_empty() {
        println!("Counters:");
        for counter in &view.counters {
            let whose = match (counter.player_name.as_str(), counter.server) {
                ("", 0) => "all".to_owned(),
                ("", server) => names.server(server),
                (player, _) => printable(player),
            };
            println!("     {} ({}): {}", printable(&counter.counter), printable(&whose), counter.value);
        }
        if view.counters_kept > view.counters.len() {
            println!("     and {} more", view.counters_kept - view.counters.len());
        }
    }
    DONE
}

/// `huragok event-rules unmark <number>`: a mark lifted by hand, by its number in `marks`, asked first.
fn unmark(data: &DataFolder, args: &Args, number: &str) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let Some(mark) = number.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| view.marks.get(n)) else {
        eprintln!("There's no mark {}: `huragok event-rules marks` numbers them.", printable(number.trim()));
        return FAILED;
    };
    let about = if mark.about.is_empty() { String::new() } else { format!(" about {}", printable(&mark.about_name)) };
    if !sure(args, &format!("Lift the mark {} on {}{about}?", mark.mark, printable(&mark.player_name))) {
        return FAILED;
    }
    let edit = RuleEdit::Unmark { mark: mark.mark.clone(), player: mark.player.clone(), about: mark.about.clone(), server: mark.server };
    request(data, args, edit).map_or_else(|code| code, |a| said(&a))
}

fn list(data: &DataFolder, args: &Args) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    if view.rules.is_empty() {
        println!("No event rules. `huragok event-rules templates` lists the templates to start from.");
    }
    for (n, shown) in view.rules.iter().enumerate() {
        let state = if shown.rule.on { "on " } else { "off" };
        println!("{:>3}. [{state}] {} (rule {})", n + 1, printable(&shown.rule.name), shown.rule.id);
        if let Some(first) = shown.read.first() {
            println!("          {}", printable(first));
        }
    }
    for left in &view.left_out {
        println!("Left out, the others in force: {} (rule {}): {}", printable(&left.name), left.id, printable(&left.why));
    }
    println!("{} of {} rules at most. {}", view.rules.len(), view.most, printable(&channels_said(&view)));
    println!("Read one back: huragok event-rules show <rule>");
    DONE
}

fn show(data: &DataFolder, args: &Args, name: &str) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let rule = match rule_named(&view, name) {
        Ok(rule) => rule,
        Err(why) => {
            eprintln!("{}", printable(&why));
            return FAILED;
        }
    };
    if args.json {
        println!("{}", serde_json::to_string_pretty(&rule).unwrap_or_default());
        return DONE;
    }
    let servers = view.server_names();
    let names = Names { servers: &servers, channels: &view.channels };
    println!("{} (rule {}, {})", printable(&rule.name), rule.id, if rule.on { "on" } else { "off" });
    if let Some(shown) = view.rules.iter().find(|r| r.rule.id == rule.id) {
        for line in &shown.read {
            println!("  {}", printable(line));
        }
    }
    // A rule on the vote gate, where a server's file hasn't the gate on (the host adds it by hand)
    if let Some(note) = vergil::gate_note(&rule, &view.servers) {
        println!("  ! {}", printable(&note));
    }
    println!("As lines (for edit):");
    println!("  --when {}", shell_quoted(&lines::trigger_line(&rule.when)));
    for condition in &rule.only_if {
        // An any_of is its line, then a line for each `or`
        for line in lines::condition_line(condition, &names).lines() {
            println!("  --if {}", shell_quoted(line));
        }
    }
    for step in &rule.then {
        println!("  --then {}", shell_quoted(&lines::step_line(step, &names)));
    }
    for step in &rule.otherwise {
        println!("  --then {}", shell_quoted(&lines::otherwise_line(step, &names)));
    }
    println!("  --limits {}", shell_quoted(&lines::limits_line(&rule)));
    println!("  --on-servers {}", shell_quoted(&lines::servers_line(&rule.servers, &names)));
    let runs: Vec<_> = view.runs.iter().filter(|r| r.rule == rule.id).take(5).collect();
    if !runs.is_empty() {
        println!("Its last runs:");
        for run in runs {
            let when = jiff::Timestamp::from_second(run.time)
                .map(|t| {
                    let d = jiff::tz::TimeZone::system().to_datetime(t);
                    format!("{:04}-{:02}-{:02} {:02}:{:02}", d.year(), d.month(), d.day(), d.hour(), d.minute())
                })
                .unwrap_or_default();
            println!("  {when} on {} ({}): {}", printable(&run.server), run.how, printable(&run.result));
        }
    }
    DONE
}

fn add(data: &DataFolder, args: &Args, name: &str) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let rule = if let Some(key) = &args.template {
        let Some(template) = templates::find(key) else {
            eprintln!("There's no template {key}: `huragok event-rules templates` lists them.");
            return USAGE;
        };
        let channel = match args.channel.as_deref().map(|c| channel_of(&view, c)).transpose() {
            Ok(channel) => channel,
            Err(why) => {
                eprintln!("{}", printable(&why));
                return USAGE;
            }
        };
        if template.posts() && channel.is_none() {
            eprintln!("The template {} posts to Discord: say where with --channel <#channel>. {}", template.key, printable(&channels_said(&view)));
            return USAGE;
        }
        let mut rule = template.rule(channel.as_deref());
        if let Some(name) = args.name.as_deref().or((!name.trim().is_empty()).then_some(name)) {
            rule.name = name.trim().to_owned();
        }
        rule
    } else if let Some(file) = &args.file {
        match from_file(file) {
            Ok(mut rule) => {
                rule.id = 0;
                if let Some(name) = &args.name {
                    rule.name = name.trim().to_owned();
                }
                rule
            }
            Err(why) => {
                eprintln!("{}", printable(&why));
                return FAILED;
            }
        }
    } else {
        if name.trim().is_empty() || args.when.is_none() || args.then_lines.is_empty() {
            eprintln!("huragok event-rules add <name> --when <line> [--if <line>]… --then <line>… (or --template <key>, or --file <rule.json>)");
            return USAGE;
        }
        let blank = EventRule::new(name.trim(), vergil::event_rules::Trigger::Join, Vec::new());
        match with_lines(blank, args, &view) {
            Ok(rule) => rule,
            Err(why) => {
                eprintln!("Not saved: {}", printable(&why));
                return FAILED;
            }
        }
    };
    let mut rule = rule;
    if args.off {
        rule.on = false;
    }
    // A template or a file takes the lines given too, as an edit would
    if args.template.is_some() || args.file.is_some() {
        let rule_with = with_lines(rule, &Args { channel: None, ..args.clone() }, &view);
        match rule_with {
            Ok(with) => rule = with,
            Err(why) => {
                eprintln!("Not saved: {}", printable(&why));
                return FAILED;
            }
        }
    }
    request(data, args, RuleEdit::Save { rule }).map_or_else(|code| code, |a| said(&a))
}

fn edit(data: &DataFolder, args: &Args, name: &str) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    let before = match rule_named(&view, name) {
        Ok(rule) => rule,
        Err(why) => {
            eprintln!("{}", printable(&why));
            return FAILED;
        }
    };
    let mut rule = before.clone();
    if let Some(file) = &args.file {
        match from_file(file) {
            Ok(read) => rule = EventRule { id: before.id, on: before.on, ..read },
            Err(why) => {
                eprintln!("{}", printable(&why));
                return FAILED;
            }
        }
    }
    if let Some(name) = &args.name {
        rule.name = name.trim().to_owned();
    }
    let none = args.if_lines.len() == 1 && args.if_lines[0].trim().eq_ignore_ascii_case("none");
    let given = Args { if_lines: if none { Vec::new() } else { args.if_lines.clone() }, ..args.clone() };
    rule = match with_lines(rule, &given, &view) {
        Ok(rule) => rule,
        Err(why) => {
            eprintln!("Not saved: {}", printable(&why));
            return FAILED;
        }
    };
    if none {
        rule.only_if.clear();
    }
    if rule == before {
        println!("Nothing to change: give --name, --when, --if, --then, --limits, --on-servers, --channel or --file.");
        return USAGE;
    }
    request(data, args, RuleEdit::Save { rule }).map_or_else(|code| code, |a| said(&a))
}

fn try_it(data: &DataFolder, args: &Args) -> u8 {
    let view = match view(data, args) {
        Ok(view) => view,
        Err(code) => return code,
    };
    // The rule is the words before the server's (a server named last, when one is), else all of them
    let (rule, server) = match rule_and_server(&view, &args.words[2..]) {
        Ok(found) => found,
        Err((code, why)) => {
            eprintln!("{}", printable(&why));
            return code;
        }
    };
    let answer = match request(data, args, RuleEdit::Try { rule: rule.id, server: server.id }) {
        Ok(answer) => answer,
        Err(code) => return code,
    };
    let Some(tried) = answer.tried.clone() else { return said(&answer) };
    println!("{} It would:", printable(&answer.message));
    for line in &tried.said {
        println!("  - {}", printable(line));
    }
    if !args.send {
        // A dry run says OTHERWISE's steps too; --send sends THEN's alone
        let what = if rule.otherwise.is_empty() { "Send it once" } else { "Send its THEN steps once (never its OTHERWISE ones)" };
        println!("{what}, for real, as a test run that never counts toward its limits: add --send");
        return DONE;
    }
    if !sure(args, &format!("Send “{}” once on {}, for real?", tried.name, tried.server_name)) {
        return FAILED;
    }
    request(data, args, RuleEdit::Send { trial: tried.trial }).map_or_else(|code| code, |a| said(&a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vergil::event_rules::Scope;
    use vergil::{RuleShown, ServerShown};

    fn view() -> RulesView {
        let rule = |id: i64, name: &str| RuleShown { rule: EventRule { id, ..EventRule::new(name, vergil::event_rules::Trigger::Full, vec![Step::Shuffle]) }, read: Vec::new() };
        RulesView {
            rules: vec![rule(4, "Welcome"), rule(7, "Twice"), rule(8, "twice")],
            servers: vec![ServerShown { id: 1, name: "Alpha".into(), up: true, gate: Some(false) }],
            channels: vec![("123456789012345678".into(), "staff".into())],
            ..RulesView::default()
        }
    }

    #[test]
    fn every_reads_a_bare_number_as_minutes_as_a_rules_every_does() {
        // `--every 90` is every 90 minutes, as `--when "every 90"` is (the audit of 7 December 2026, G14: it was 90 s)
        assert_eq!(every_seconds("90"), Ok(90 * 60));
        assert_eq!(every_seconds(" 30M "), Ok(30 * 60));
        assert_eq!(every_seconds("90s"), Ok(90));
        assert_eq!(every_seconds("2h"), Ok(2 * 3600));
        assert!(every_seconds("an hour").is_err());
    }

    #[test]
    fn a_rule_is_named_by_its_number_or_its_name_and_a_channel_by_its_name() {
        let view = view();
        assert_eq!(rule_named(&view, "4").unwrap().name, "Welcome");
        assert_eq!(rule_named(&view, "#7").unwrap().name, "Twice");
        assert_eq!(rule_named(&view, "WELCOME").unwrap().id, 4);
        assert!(rule_named(&view, "twice").unwrap_err().contains("name it by its number"));
        assert!(rule_named(&view, "nope").unwrap_err().contains("There's no event rule nope"));
        assert_eq!(channel_of(&view, "#staff").unwrap(), "123456789012345678");
        assert!(channel_of(&view, "#general").is_err());
    }

    #[test]
    fn lines_given_change_only_what_they_name() {
        let view = view();
        let rule = view.rules[0].rule.clone();
        let args = crate::parse(&["event-rules".into(), "edit".into(), "4".into(), "--when".into(), "join".into(), "--then".into(), "tell_player: Hi {player}".into(), "--then".into(), "post #staff: {player} joined".into(), "--limits".into(), "cooldown 10".into()]).unwrap();
        let changed = with_lines(rule, &args, &view).unwrap();
        assert_eq!(changed.when, vergil::event_rules::Trigger::Join);
        assert_eq!(changed.then.len(), 2);
        assert_eq!((changed.cooldown, changed.per_hour), (10, 120), "a new trigger's own limits, then what's given");
        assert_eq!(changed.servers, Scope::Every);
    }

    // ---- the editors' audit (stage 9, 29 December 2026)

    #[test]
    fn a_channel_given_reaches_the_otherwise_posts_too() {
        let view = view();
        let line = |words: &[&str]| crate::parse(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).unwrap();
        let rule = view.rules[0].rule.clone();
        let args = line(&["event-rules", "edit", "4", "--if", "muted", "--then", "post: {server} is full", "--then", "otherwise: post: not yet", "--channel", "#staff"]);
        let changed = with_lines(rule, &args, &view).unwrap();
        let channels: Vec<&str> = changed.then.iter().chain(&changed.otherwise).filter_map(|s| if let Step::Post { channel, .. } = s { Some(channel.as_str()) } else { None }).collect();
        assert_eq!(channels, ["123456789012345678", "123456789012345678"], "{changed:?}");
    }

    #[test]
    fn shows_lines_paste_back_into_the_shell_whole() {
        assert_eq!(shell_quoted("players 2-16"), "\"players 2-16\"", "a plain line as before");
        assert_eq!(shell_quoted("say: {player}, it's late"), "\"say: {player}, it's late\"");
        let quoted = shell_quoted("name_is O\"Brien");
        let dollar = shell_quoted("say: it's $5");
        if cfg!(windows) {
            assert_eq!((quoted.as_str(), dollar.as_str()), ("'name_is O\"Brien'", "'say: it''s $5'"), "PowerShell's single quotes");
        } else {
            assert_eq!((quoted.as_str(), dollar.as_str()), ("'name_is O\"Brien'", "'say: it'\\''s $5'"), "a POSIX shell's single quotes");
        }
        let bell = shell_quoted("say: a\u{7}b");
        assert!(!bell.contains('\u{7}') && bell.contains("a\\u{7}b"), "never a control character: {bell}");
    }

    #[test]
    fn a_marks_names_reach_the_terminal_printable() {
        let view = view();
        let servers = view.server_names();
        let names = Names { servers: &servers, channels: &view.channels };
        let mark = vergil::MarkShown {
            mark: "kick_voted".into(),
            player: "a".repeat(64),
            player_name: "Ann".into(),
            about: "b".repeat(64),
            about_name: "Bo\u{1b}[2J".into(),
            server: 1,
            left: Some(1800),
        };
        let said = mark_said(0, &mark, &names);
        assert_eq!(said, "  1. kick_voted on Ann about Bo\\u{1b}[2J, Alpha, 30 minutes left");
    }

    #[test]
    fn try_finds_a_rule_whose_name_ends_in_a_servers_name() {
        let mut view = view();
        let named = |id: i64, name: &str| RuleShown { rule: EventRule { id, ..EventRule::new(name, vergil::event_rules::Trigger::Full, vec![Step::Shuffle]) }, read: Vec::new() };
        view.rules.push(named(9, "Hello Alpha"));
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let found = |text: &str| rule_and_server(&view, &words(text)).map(|(rule, server)| (rule.id, server.name));
        assert_eq!(found("Hello Alpha"), Ok((9, "Alpha".to_owned())), "the rule's whole name, on the one server up");
        assert_eq!(found("Hello Alpha Alpha"), Ok((9, "Alpha".to_owned())));
        assert_eq!(found("Welcome Alpha"), Ok((4, "Alpha".to_owned())));
        assert_eq!(found("Welcome"), Ok((4, "Alpha".to_owned())));
        assert!(matches!(found("nope"), Err((FAILED, why)) if why.contains("no event rule nope")));
        assert!(matches!(found("nope Alpha"), Err((FAILED, why)) if why.contains("no event rule nope:")), "the words before the server named");
    }

    #[test]
    fn a_tier_c_rules_lines_carry_its_restart_switch_and_a_rule_on_the_gate_is_told_where_it_isnt_on() {
        let view = view();
        let line = |words: &[&str]| crate::parse(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).unwrap();
        let rule = view.rules[0].rule.clone();
        let weights = with_lines(rule.clone(), &line(&["event-rules", "edit", "4", "--when", "every 30", "--then", "weight map Guardian 10", "--limits", "restart keep"]), &view).unwrap();
        assert!(!weights.reset_at_restart && weights.changes_live());
        assert!(vergil::event_rules::lines::limits_line(&weights).ends_with("restart keep"));
        let gate = with_lines(rule, &line(&["event-rules", "edit", "4", "--when", "vote_gate kick", "--then", "deny_vote: Not yet"]), &view).unwrap();
        let note = vergil::gate_note(&gate, &view.servers).unwrap();
        assert!(note.contains("isn't on in the dedicated.toml of Alpha,") && note.contains("by hand"), "{note}");
    }
}
