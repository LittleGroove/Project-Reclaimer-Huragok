//! `huragok say <server|all> <text>` (D27): a `[Server]` line through Vergil's `say` path, as `!say` sends it, on one
//! server or every server, 4 at a time; each server's answer (or its silence) counted, then one closing tally,
//! "Sent to 5 of 6: Bravo didn't answer".

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use superintendent::Level;

use super::{Fleet, means_all};
use crate::ipc::Reply;
use crate::say::from;

/// Servers said to at once (the rest wait their turn).
pub const AT_ONCE: usize = 4;
/// How long a server's console gets to answer before it's counted as not answering (the line may still go).
pub const ANSWER_LIMIT: Duration = Duration::from_secs(20);
/// How long `huragok say` waits for the tally: every server's turn, 4 at a time, at most.
pub fn wait_for(servers: usize) -> Duration {
    let rounds = u32::try_from(servers.div_ceil(AT_ONCE).max(1)).unwrap_or(u32::MAX);
    ANSWER_LIMIT.saturating_mul(rounds) + Duration::from_secs(10)
}

/// One `huragok say` under way.
pub struct Saying {
    /// Where the tally goes.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// What everyone reads.
    text: String,
    /// Who it's said for.
    by: String,
    /// Servers still to say it on: (id, name).
    queue: VecDeque<(i64, String)>,
    /// Said, waiting on each's answer: (ticket, id, name, since).
    waiting: Vec<(u64, i64, String, Instant)>,
    /// How each went: (name, why not; empty when it went).
    done: Vec<(String, String)>,
    /// How many servers in all.
    total: usize,
    /// Every server (`all`), for the tally's words.
    all: bool,
}

/// The closing tally: "Sent to Alpha.", "Sent to 5 of 6: Bravo didn't answer.", "Not sent: Alpha's console isn't
/// connected." Whether every server took it.
pub fn tally(done: &[(String, String)], total: usize, all: bool) -> (bool, String) {
    let sent: Vec<&str> = done.iter().filter(|(_, why)| why.is_empty()).map(|(name, _)| name.as_str()).collect();
    let missed: Vec<String> = done.iter().filter(|(_, why)| !why.is_empty()).map(|(name, why)| format!("{name} {why}")).collect();
    let ok = missed.is_empty() && !sent.is_empty();
    let text = match (sent.len(), all) {
        (0, _) => format!("Not sent: {}.", missed.join("; ")),
        (n, true) if missed.is_empty() => format!("Sent to all {n} servers."),
        (1, false) if missed.is_empty() => format!("Sent to {}.", sent[0]),
        (n, _) if missed.is_empty() => format!("Sent to {n} of {total}."),
        (n, _) => format!("Sent to {n} of {total}: {}.", missed.join("; ")),
    };
    (ok, text)
}

impl Fleet {
    /// A `huragok say` begins: the servers it names, the first 4 said to now.
    pub(super) fn say_begin(&mut self, server: &str, text: &str, by: &str, reply: tokio::sync::oneshot::Sender<Reply>) {
        let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if text.trim().is_empty() {
            let _ = reply.send(Reply::no("There's nothing to say: huragok say <server|all> <text>"));
            return;
        }
        let targets = self.targets(server);
        if targets.is_empty() {
            let _ = reply.send(Reply::no(format!("There's no server called '{}'.", server.trim())));
            return;
        }
        let queue: VecDeque<(i64, String)> = targets.iter().map(|&i| (self.units[i].id, self.units[i].found.name.clone())).collect();
        let total = queue.len();
        let all = means_all(server);
        self.says.push(Saying { reply, text: text.trim().to_owned(), by: by.trim().to_owned(), queue, waiting: Vec::new(), done: Vec::new(), total, all });
        let index = self.says.len() - 1;
        self.say_next(index);
    }

    /// The next servers said to, up to 4 waiting at once; once every server has answered (or not), the tally.
    fn say_next(&mut self, index: usize) {
        while self.says[index].waiting.len() < AT_ONCE {
            let Some((id, name)) = self.says[index].queue.pop_front() else { break };
            let (text, by) = (self.says[index].text.clone(), self.says[index].by.clone());
            match self.vergil_do(|vergil, _| vergil.say_as(id, &text, &by)) {
                Ok(ticket) => self.says[index].waiting.push((ticket, id, name, Instant::now())),
                Err(why) => self.says[index].done.push((name, format!("wasn't said to: {why}"))),
            }
        }
        if self.says[index].waiting.is_empty() && self.says[index].queue.is_empty() {
            let saying = self.says.remove(index);
            let (ok, text) = tally(&saying.done, saying.total, saying.all);
            let level = if ok { Level::Info } else { Level::Warning };
            let line = format!("a [Server] line asked over the local connection (\"{}\"): {text}", saying.text);
            self.say(from::VERGIL, level, None, "say", &line);
            let _ = saying.reply.send(Reply { ok, message: text, ..Reply::default() });
        }
    }

    /// Vergil's word on one server's line (its ticket).
    pub(super) fn said_on(&mut self, ticket: u64, ok: bool, why: &str) {
        let Some(index) = self.says.iter().position(|s| s.waiting.iter().any(|w| w.0 == ticket)) else { return };
        let saying = &mut self.says[index];
        let Some(at) = saying.waiting.iter().position(|w| w.0 == ticket) else { return };
        let (_, _, name, _) = saying.waiting.remove(at);
        let why = if ok { String::new() } else if why.trim().is_empty() { "refused it".to_owned() } else { format!("refused it: {}", why.trim()) };
        saying.done.push((name, why));
        self.say_next(index);
    }

    /// Each tick: a server that hasn't answered within [`ANSWER_LIMIT`] is counted as not answering (its line may still
    /// go), and the next goes; a `huragok say` nobody waits for any more is let go.
    pub(super) fn says_tick(&mut self) {
        let mut index = 0;
        while index < self.says.len() {
            if self.says[index].reply.is_closed() {
                self.says.remove(index);
                continue;
            }
            let late: Vec<usize> = self.says[index].waiting.iter().enumerate().filter(|(_, w)| w.3.elapsed() >= ANSWER_LIMIT).map(|(i, _)| i).collect();
            if late.is_empty() {
                index += 1;
                continue;
            }
            for at in late.into_iter().rev() {
                let (_, _, name, _) = self.says[index].waiting.remove(at);
                self.says[index].done.push((name, "didn't answer".to_owned()));
            }
            let before = self.says.len();
            self.say_next(index);
            if self.says.len() == before {
                index += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(name, why)| ((*name).to_owned(), (*why).to_owned())).collect()
    }

    #[test]
    fn the_tally_says_how_many_took_it_and_who_didnt_and_why() {
        let five = done(&[("Alpha", ""), ("Bravo", "didn't answer"), ("Charlie", ""), ("Delta", ""), ("Echo", ""), ("Foxtrot", "")]);
        assert_eq!(tally(&five, 6, true), (false, "Sent to 5 of 6: Bravo didn't answer.".into()));
        assert_eq!(tally(&done(&[("Alpha", ""), ("Bravo", "")]), 2, true), (true, "Sent to all 2 servers.".into()));
        assert_eq!(tally(&done(&[("Alpha", "")]), 1, false), (true, "Sent to Alpha.".into()));
        assert_eq!(
            tally(&done(&[("Alpha", "wasn't said to: its console isn't connected")]), 1, false),
            (false, "Not sent: Alpha wasn't said to: its console isn't connected.".into())
        );
        assert_eq!(tally(&done(&[("Alpha", ""), ("Bravo", "refused it: say refused")]), 2, true).1, "Sent to 1 of 2: Bravo refused it: say refused.");
    }

    #[test]
    fn the_terminal_waits_for_every_round_of_four() {
        assert_eq!(wait_for(1), ANSWER_LIMIT + Duration::from_secs(10));
        assert_eq!(wait_for(6), ANSWER_LIMIT * 2 + Duration::from_secs(10));
        assert_eq!(wait_for(0), ANSWER_LIMIT + Duration::from_secs(10));
    }
}
