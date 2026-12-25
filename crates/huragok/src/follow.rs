//! `huragok say` and `huragok logs --follow` (D27): a `[Server]` line said from the terminal, and the live log read in
//! one, both through the running service (started first when it isn't running, A4).

use std::time::{Duration, Instant};

use service::DataFolder;
use service::feed::{EventLine, Update};
use service::ipc::{self, Request, Unanswered};
use service::say::printable;

use crate::{Args, DONE, FAILED, USAGE, ensure_running};

/// How many of the latest lines `logs --follow` shows before it follows.
pub const LAST: usize = 20;

/// `huragok say <server|all> <text> [--by <name>]`: answered once every server has, with one tally.
pub(crate) fn say(data: &DataFolder, args: &Args) -> u8 {
    let (Some(server), Some(_)) = (args.words.get(1), args.words.get(2)) else {
        eprintln!("huragok say <server|all> <text>: a server's name (in quotes when it has spaces), #n or all, then the words");
        return USAGE;
    };
    let text = args.words[2..].join(" ");
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{}", printable(&why));
        return FAILED;
    }
    // Every server's turn, 4 at a time: the service answers once the last has (or was given up on)
    let servers = ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT).ok().and_then(|r| r.status).map_or(1, |s| s.rows.len());
    let request = Request::Say { server: server.clone(), text, by: args.by.clone().unwrap_or_default() };
    match ipc::ask(data, &request, service::fleet::say_wait(servers)) {
        Ok(reply) => {
            for line in reply.message.lines() {
                if reply.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
            }
            if reply.ok { DONE } else { FAILED }
        }
        Err(unanswered) => {
            eprintln!("{unanswered}");
            FAILED
        }
    }
}

/// The part `--part` names, as the log tags it (`HRGK`, `SUPT`, `VRGL`).
pub fn part_of(word: &str) -> Result<String, String> {
    let tag = word.trim().to_uppercase();
    let tags: Vec<&str> = lore::who_is_who().iter().map(|(tag, _, _)| *tag).collect();
    if tags.contains(&tag.as_str()) {
        Ok(tag)
    } else {
        Err(format!("--part {word}: it's {}", tags.iter().map(|t| t.to_lowercase()).collect::<Vec<_>>().join(", ")))
    }
}

/// One event as `logs --follow` writes it, or `None` when the filters leave it out: the time on this computer's clock,
/// its part, its server, `!` before a warning and `!!` before an error, as the log panel marks them; control characters
/// from players and servers shown as `\u{..}`, never acted on (`printable`, as every command prints them).
pub fn line_of(event: &EventLine, server: Option<i64>, part: Option<&str>, zone: &jiff::tz::TimeZone) -> Option<String> {
    if server.is_some_and(|id| event.server != Some(id)) || part.is_some_and(|p| !event.part.eq_ignore_ascii_case(p)) {
        return None;
    }
    let time = jiff::Timestamp::from_second(event.time)
        .map(|t| zone.to_datetime(t))
        .map(|local| format!("{:02}:{:02}:{:02}", local.hour(), local.minute(), local.second()))
        .unwrap_or_default();
    let mark = match event.level.as_str() {
        "error" => "!! ",
        "warning" => "! ",
        _ => "",
    };
    let on = if event.server_name.is_empty() { String::new() } else { format!("{}: ", event.server_name) };
    Some(printable(&format!("{time} {} {mark}{on}{}", event.part, event.text)))
}

/// `huragok logs --follow [--server <name>] [--part <hrgk|supt|vrgl>]`: the live feed's events as they're written,
/// the last 20 first, until Ctrl+C. A feed let go (fallen behind) is joined again from the last line shown, losing
/// nothing; Huragok stopping ends it.
pub(crate) fn logs(data: &DataFolder, args: &Args) -> u8 {
    if !args.follow || args.words.len() > 1 {
        eprintln!("huragok logs --follow [--server <name>] [--part hrgk|supt|vrgl]: the live log (the window's log panel has the rest)");
        return USAGE;
    }
    let part = match args.part.as_deref().map(part_of).transpose() {
        Ok(part) => part,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{}", printable(&why));
        return FAILED;
    }
    let zone = jiff::tz::TimeZone::system();
    let mut server: Option<i64> = None;
    let mut after: Option<i64> = None;
    let mut first = true;
    let mut wrong: Option<String> = None;
    loop {
        let request = Request::Watch { console: None, after };
        // The newest event printed from this watch: one written between the service's last feed tick and this watch
        // comes in the first batch (read from the database) and again in the tick's, so each is printed once (the
        // audit of 7 December 2026, G4, as the window's model takes them). Per watch: a Huragok put back on its copy of
        // the database (an update rolled back) writes ids again from below the last one printed before
        let mut printed: Option<i64> = None;
        let watched = ipc::watch(data, &request, |update| {
            match update {
                Update::Snapshot { snapshot } => {
                    if let Some(name) = &args.server
                        && server.is_none()
                    {
                        let rows: Vec<&ipc::Row> = snapshot.status.rows.iter().collect();
                        match named(&rows, name) {
                            Some(id) => server = Some(id),
                            None => {
                                wrong = Some(format!("no server called '{name}'"));
                                return false;
                            }
                        }
                    }
                }
                Update::Events { events } => {
                    let fresh: Vec<&EventLine> = events.iter().filter(|e| printed.is_none_or(|newest| e.id > newest)).collect();
                    let lines: Vec<String> = fresh.iter().filter_map(|e| line_of(e, server, part.as_deref(), &zone)).collect();
                    let skip = if first { lines.len().saturating_sub(LAST) } else { 0 };
                    first = false;
                    for line in &lines[skip..] {
                        println!("{line}");
                    }
                    if let Some(newest) = fresh.iter().map(|e| e.id).max() {
                        printed = Some(newest);
                        after = Some(newest);
                    }
                }
                Update::Console { .. } | Update::Raise => {}
            }
            true
        });
        if let Some(why) = wrong {
            eprintln!("{why}");
            return USAGE;
        }
        match watched {
            Ok(()) => {
                // Let go (fallen behind) or closing: joined again while Huragok runs
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline && !service::lock::held(data) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if !service::lock::held(data) {
                    println!("Huragok has stopped");
                    return DONE;
                }
            }
            Err(Unanswered::NotRunning) => {
                println!("Huragok has stopped");
                return DONE;
            }
            Err(unanswered) => {
                eprintln!("{unanswered}");
                return FAILED;
            }
        }
    }
}

/// The server a name means among the rows: its name or slug in any case, or `#n`.
fn named(rows: &[&ipc::Row], name: &str) -> Option<i64> {
    let lower = name.trim().to_lowercase();
    let by_number = lower.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()).and_then(|n| rows.get(n.wrapping_sub(1)));
    by_number.or_else(|| rows.iter().find(|row| row.name.to_lowercase() == lower || row.slug == lower)).map(|row| row.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: i64, part: &str, level: &str, server: Option<(i64, &str)>, text: &str) -> EventLine {
        EventLine {
            id,
            time: 1_796_000_000,
            part: part.into(),
            level: level.into(),
            server: server.map(|s| s.0),
            server_name: server.map(|s| s.1.to_owned()).unwrap_or_default(),
            kind: "log".into(),
            text: text.into(),
        }
    }

    #[test]
    fn a_line_is_its_time_part_and_server_marked_as_the_log_panel_marks_it_and_cleaned() {
        let utc = jiff::tz::TimeZone::UTC;
        let started = event(1, "SUPT", "info", Some((3, "Alpha")), "started `dedicated` (process 5)");
        assert_eq!(line_of(&started, None, None, &utc).as_deref(), Some("00:53:20 SUPT Alpha: started `dedicated` (process 5)"));
        let crashed = event(2, "SUPT", "error", Some((3, "Alpha")), "crashed");
        assert_eq!(line_of(&crashed, None, None, &utc).as_deref(), Some("00:53:20 SUPT !! Alpha: crashed"));
        let warned = event(3, "VRGL", "warning", None, "a player's name\u{1b}[2J\u{7} rang");
        assert_eq!(line_of(&warned, None, None, &utc).as_deref(), Some("00:53:20 VRGL ! a player's name\\u{1b}[2J\\u{7} rang"), "no control character reaches the terminal: each is shown, never acted on");
        // One server's, one part's
        assert_eq!(line_of(&started, Some(4), None, &utc), None);
        assert!(line_of(&started, Some(3), Some("SUPT"), &utc).is_some());
        assert_eq!(line_of(&warned, None, Some("SUPT"), &utc), None);
        assert_eq!(part_of("vrgl"), Ok("VRGL".into()));
        let wrong = part_of("frog").unwrap_err();
        assert!(["hrgk", "supt", "vrgl"].iter().all(|p| wrong.contains(p)), "{wrong}");
    }

    #[test]
    fn a_server_is_named_by_its_name_slug_or_number() {
        let rows = [
            ipc::Row { id: 7, name: "Big Team Battle".into(), slug: "btb".into(), ..ipc::Row::default() },
            ipc::Row { id: 9, name: "Alpha".into(), slug: "alpha".into(), ..ipc::Row::default() },
        ];
        let rows: Vec<&ipc::Row> = rows.iter().collect();
        assert_eq!(named(&rows, "big team battle"), Some(7));
        assert_eq!(named(&rows, "BTB"), Some(7));
        assert_eq!(named(&rows, "#2"), Some(9));
        assert_eq!(named(&rows, "Charlie"), None);
    }
}
