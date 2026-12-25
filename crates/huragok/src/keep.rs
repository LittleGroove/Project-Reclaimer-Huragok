//! Export, import and clean up from the terminal (E8, X8): `huragok export` works alone (it only reads the database,
//! so it works whether Huragok runs or not, A4), `import` and `cleanup` go through the running service (the one
//! writer, which knows what's running), started first if it isn't.

use std::path::{Path, PathBuf};

use service::DataFolder;
use service::cleanup::shown_size;
use service::ipc::{self, Request};
use service::say::printable;
use service::transfer::{self, Part, Secret};

use crate::edit::{ask, sure};
use crate::{Args, DONE, FAILED, USAGE};

/// The parts and secrets named on the command line: every part when none is named; no secret unless named.
pub fn picked(args: &Args) -> Result<(Vec<Part>, Vec<Secret>), String> {
    let mut parts = Vec::new();
    match &args.parts {
        None => parts.extend(Part::ALL),
        Some(text) => {
            for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
                if word == "all" {
                    parts.extend(Part::ALL);
                    continue;
                }
                let part = Part::parse(word).ok_or_else(|| {
                    format!("--parts: '{word}' isn't a part: {}, or all", Part::ALL.map(Part::word).join(", "))
                })?;
                parts.push(part);
            }
        }
    }
    let mut secrets = Vec::new();
    for word in args.secrets.iter().flat_map(|s| s.split(',')).map(str::trim).filter(|w| !w.is_empty()) {
        let secret = Secret::parse(word).ok_or_else(|| format!("--secret: '{word}' isn't one: {}", Secret::ALL.map(Secret::word).join(", ")))?;
        secrets.push(secret);
    }
    parts.sort();
    parts.dedup();
    secrets.sort();
    secrets.dedup();
    Ok((parts, secrets))
}

/// `huragok export [--parts <p,p>] [--secret <name>]… [-o <file or folder>]`: alone, reading the database.
pub(crate) fn export(data: &DataFolder, args: &Args) -> u8 {
    let (parts, secrets) = match picked(args) {
        Ok(picked) => picked,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    let now = jiff::Timestamp::now().as_second();
    let named = args.output.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
    let to = transfer::destination(&named, data.root(), now);
    match transfer::export(&data.database(), &parts, &secrets, &to, now) {
        Ok(exported) => {
            println!("Exported: {} ({})", exported.path, shown_size(exported.bytes));
            println!("Parts: {}", exported.parts.iter().map(|p| p.word()).collect::<Vec<_>>().join(", "));
            for (table, count) in &exported.counts {
                println!("  {count} {}", printable(table));
            }
            if exported.secrets.is_empty() {
                println!("No secret is in it: the bot's token, webhook addresses and the stand-in key go in only when named (--secret).");
            }
            for warning in &exported.warnings {
                println!("! {}", printable(warning));
            }
            println!("On the other Huragok: huragok import <this file> --check shows what it would add; without --check it adds it (it never wipes anything there).");
            DONE
        }
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}

fn said(reply: &ipc::Reply) {
    let lines: Vec<String> = match &reply.imported {
        Some(imported) => imported.lines(),
        None => reply.message.lines().map(str::to_owned).collect(),
    };
    for line in lines {
        if reply.ok { println!("{}", printable(&line)) } else { eprintln!("{}", printable(&line)) }
    }
}

/// The file as the service reads it (its own folder is elsewhere): made absolute.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The second confirm Discord's part asks for coming into a Huragok with tickets of its own (D26): `--yes` is the first
/// and never this one, which a person types at a terminal (`yes`, in full); with nobody to answer, no.
pub(crate) fn confirmed_twice(question: &str) -> bool {
    use std::io::{BufRead, IsTerminal, Write};
    println!("{}", printable(question));
    if !std::io::stdin().is_terminal() {
        println!("  Nobody is here to answer, and --yes doesn't answer this one: run it in a terminal");
        return false;
    }
    print!("  Type yes to bring it in anyway [no]: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().eq_ignore_ascii_case("yes")
}

/// `huragok import <file> [--check] [--parts <p,p>] [--yes]`: through the running service. It looks first; an import
/// that gives faculty or the host asks the extra confirm (D24); Discord's part into a Huragok with tickets of its own is
/// refused unless `--yes` and a second confirm typed at the terminal (D26).
pub(crate) fn import(data: &DataFolder, args: &Args) -> u8 {
    let Some(file) = args.words.get(1) else {
        eprintln!("huragok import <export file> [--check] [--parts <p,p>] [--yes]");
        return USAGE;
    };
    let parts: Vec<String> = match args.parts {
        None => Vec::new(),
        Some(_) => match picked(args) {
            Ok((parts, _)) => parts.iter().map(|p| p.word().to_owned()).collect(),
            Err(why) => {
                eprintln!("{why}");
                return USAGE;
            }
        },
    };
    let file = absolute(Path::new(file)).display().to_string();
    let request = |check: bool, sure: bool, discord_anyway: bool| Request::Import { file: file.clone(), check, sure, parts: parts.clone(), discord_anyway };
    let look = match ask(data, args, &request(true, false, false)) {
        Ok(reply) => reply,
        Err(code) => return code,
    };
    let Some(preview) = look.imported.clone().filter(|_| look.ok) else {
        said(&look);
        return FAILED;
    };
    let about = &preview.about;
    // In this computer's own time, its zone said, as the report says every time
    let made = jiff::Timestamp::from_second(about.made).map(crate::report::local).unwrap_or_default();
    println!("{} made {made} by Huragok {} (parts: {})", file, about.version, about.parts.iter().map(|p| p.word()).collect::<Vec<_>>().join(", "));
    if args.check {
        println!("What it would add (nothing was changed):");
        said(&look);
        return DONE;
    }
    let mut discord_anyway = false;
    if let Some(why) = &preview.discord_refused {
        println!("{}.", printable(why));
        let others: Vec<&str> = about.parts.iter().filter(|p| **p != Part::Discord).map(|p| p.word()).collect();
        if !args.yes {
            eprintln!("Nothing was imported.");
            if !others.is_empty() {
                eprintln!("  The rest without it: huragok import \"{file}\" --parts {}", others.join(","));
            }
            eprintln!("  Discord's part anyway: add --yes, then confirm again when asked");
            return FAILED;
        }
        let question = "Bring Discord's part into this Huragok anyway? Its tickets and the export's will sit side by side under \
                        one bot: the export's keep their numbers, so this Huragok's own on those numbers move up (numbers your \
                        staff quote change), and the bot's boards become the export's. Nothing undoes it by itself.";
        if !confirmed_twice(question) {
            eprintln!("Nothing was imported.");
            return FAILED;
        }
        discord_anyway = true;
    }
    let mut confirmed = false;
    if !preview.gives.is_empty() {
        let mut question = format!("This import gives {}.", preview.gives.join("; "));
        for rank in [vergil::Rank::Faculty, vergil::Rank::Host] {
            if preview.gives.iter().any(|g| g.contains(&format!(" {} (was", rank.word()))) {
                let why = vergil::confirm_why(rank);
                question.push_str(&format!(" {}{}.", why[..1].to_uppercase(), &why[1..]));
            }
        }
        question.push_str(" Import it?");
        if !sure(args, &question) {
            return FAILED;
        }
        confirmed = true;
    }
    match ask(data, args, &request(false, confirmed, discord_anyway)) {
        Ok(reply) => {
            said(&reply);
            if reply.ok && reply.imported.as_ref().is_some_and(|i| i.applied) { DONE } else { FAILED }
        }
        Err(code) => code,
    }
}

/// `huragok cleanup [remove <number>… | remove all] [--yes]`: what Huragok made and no longer needs, each with its
/// size; nothing goes unless it's picked (X8).
pub(crate) fn cleanup(data: &DataFolder, args: &Args) -> u8 {
    let looked = match ask(data, args, &Request::Cleanup { remove: Vec::new(), sure: false }) {
        Ok(reply) => reply,
        Err(code) => return code,
    };
    if !looked.ok {
        said(&looked);
        return FAILED;
    }
    let items = looked.cleanup;
    // What's held for now, with until when: never a bare "nothing" while something waits (the switch's rehearsal,
    // 2026-12-23)
    let held = |heading: &str| {
        if !looked.held.is_empty() {
            println!("{heading}");
            for said in &looked.held {
                println!("  - {}", printable(said));
            }
        }
    };
    match args.words.get(1).map(String::as_str) {
        None => {
            if items.is_empty() && looked.held.is_empty() {
                println!("Nothing to clean up: Huragok has nothing it made and no longer needs.");
                return DONE;
            }
            if items.is_empty() {
                held("Nothing to clean up yet. Held for now:");
                return DONE;
            }
            let total: u64 = items.iter().map(|i| i.bytes).sum();
            println!("What Huragok made and no longer needs ({} in all); nothing goes unless you pick it:", shown_size(total));
            for (n, item) in items.iter().enumerate() {
                println!("  {}. {} · {} · {}", n + 1, printable(&item.what), shown_size(item.bytes), printable(&item.path));
            }
            held("Held for now, offered later:");
            println!("Remove some: huragok cleanup remove <number>… (or remove all)");
            DONE
        }
        Some("remove") => {
            let words = &args.words[2..];
            if words.is_empty() {
                eprintln!("huragok cleanup remove <number>… | remove all");
                return USAGE;
            }
            let mut picked = Vec::new();
            for word in words {
                if word == "all" {
                    picked.extend(items.iter().cloned());
                    continue;
                }
                match word.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|n| items.get(n)) {
                    Some(item) => picked.push(item.clone()),
                    None => {
                        eprintln!("{word} isn't one of the numbers `huragok cleanup` lists (1 to {})", items.len());
                        return USAGE;
                    }
                }
            }
            picked.dedup_by(|a, b| a.key == b.key);
            let total: u64 = picked.iter().map(|i| i.bytes).sum();
            let listed: Vec<String> = picked.iter().map(|i| format!("{} ({})", i.what, shown_size(i.bytes))).collect();
            let archived = picked.iter().filter(|i| i.archived).count();
            let gone = service::cleanup::what_goes(picked.len() - archived, archived);
            // What a picked item asks of its own (the webhook addresses before the takeover is proven, D16) is in the question
            let asks: Vec<&str> = picked.iter().map(|i| i.confirm.as_str()).filter(|c| !c.is_empty()).collect();
            let asks = if asks.is_empty() { String::new() } else { format!(" {}", asks.join(" ")) };
            if !sure(args, &format!("Clean up {} ({} in all)? {gone}: {}.{asks}", if picked.len() == 1 { "1 thing".to_owned() } else { format!("{} things", picked.len()) }, shown_size(total), listed.join("; "))) {
                return FAILED;
            }
            match ask(data, args, &Request::Cleanup { remove: picked.iter().map(|i| i.key.clone()).collect(), sure: true }) {
                Ok(reply) => {
                    for removed in &reply.removed {
                        if removed.ok && removed.item.archived {
                            println!("{}", printable(&service::cleanup::archived_said(removed)));
                        } else if removed.ok {
                            println!("Removed {} ({})", printable(&removed.item.path), shown_size(removed.item.bytes));
                        } else {
                            eprintln!("Not removed: {} ({})", printable(if removed.item.path.is_empty() { &removed.item.key } else { &removed.item.path }), printable(&removed.why));
                        }
                    }
                    if reply.ok { DONE } else { FAILED }
                }
                Err(code) => code,
            }
        }
        Some(_) => {
            eprintln!("huragok cleanup [remove <number>… | remove all] [--yes]");
            USAGE
        }
    }
}
