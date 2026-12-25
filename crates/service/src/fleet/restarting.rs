//! A restart now asked over the local connection (`huragok server restart <name>`, the window's and the console's
//! Restart): answered once each server's `dedicated check` is over, with its outcome (decided 24 December 2026: "it'll
//! matter in logs to see what actually happens"). Whatever runs the command, a person or a script whose output is
//! logged, learns from its output and its exit code whether the check passed and the restart is under way, refused it
//! (the server left running), or ran out of time. A server whose restart doesn't go to its check now (a countdown
//! first, one that isn't up, one refused at once) is answered at once, as before; the reply waits for the rest. Never
//! forever: the check has its own limit, a server that goes from the list is answered so, Huragok closing answers what
//! still waits, and a command that gave up is let go.

use superintendent::{Answer, RequestId};

use super::Fleet;
use crate::ipc::{self, Action, Reply};

/// One restart now waiting for its servers' checks.
pub struct Restarting {
    /// Where the reply goes.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// The server it named, as asked (`all`), for the log line.
    server: String,
    /// Each server's name and answer, in the list's order; `None` while its check runs.
    answers: Vec<(String, Option<Answer>)>,
    /// Waiting: (its place in `answers`, the unit's id, its generation, the request's number on it).
    waiting: Vec<(usize, i64, u64, RequestId)>,
}

/// A server that went from the list while its check ran.
const GONE: &str = "it went from Huragok's list of servers before its `dedicated check` finished";
/// Huragok closing while a check runs: nothing is acted on any more, so the restart doesn't happen.
const CLOSING: &str = "not restarted: Huragok closed before its `dedicated check` finished, so it's left running as it was";

/// Each server's answer as the reply carries it (one still waiting, which never reaches here but at closing, as
/// [`CLOSING`]).
fn answered(answers: Vec<(String, Option<Answer>)>) -> Vec<ipc::Answer> {
    answers
        .into_iter()
        .map(|(server, answer)| {
            let answer = answer.unwrap_or_else(|| Answer::no(CLOSING));
            ipc::Answer { server, ok: answer.ok, message: answer.message }
        })
        .collect()
}

impl Fleet {
    /// A restart now: each server it names asked, waiting for its check's outcome where its restart goes to one.
    /// Replied to once every server has answered ([`Fleet::restarts_answered`]), at once when none waits.
    pub(super) fn restart_begin(&mut self, request: ipc::Request, reply: tokio::sync::oneshot::Sender<Reply>) {
        let ipc::Request::Server { action, server, when, immediate, reason } = request else { return };
        let Some(asked) = self.server_asks(action, &server, when, immediate, &reason, true) else {
            let _ = reply.send(Reply::no(format!("no server called '{server}'")));
            return;
        };
        let mut restarting = Restarting { reply, server, answers: Vec::new(), waiting: Vec::new() };
        for (place, (name, (unit, generation), answer)) in asked.into_iter().enumerate() {
            match answer {
                Ok(answer) => restarting.answers.push((name, Some(answer))),
                Err(id) => {
                    restarting.answers.push((name, None));
                    restarting.waiting.push((place, unit, generation, id));
                }
            }
        }
        self.restarts.push(restarting);
    }

    /// The answers the servers' machines gave late, handed on: each to the restart waiting for it (the rest were
    /// called under way already, and are let go). A restart with every answer in is replied to; one whose command has
    /// gone is let go. After each message and each tick.
    pub(super) fn restarts_answered(&mut self) {
        let mut late: Vec<(i64, u64, RequestId, Answer)> = Vec::new();
        for unit in &mut self.units {
            let (id, generation) = (unit.id, unit.generation);
            late.extend(unit.take_answers().into_iter().map(|(request, answer)| (id, generation, request, answer)));
        }
        if self.restarts.is_empty() {
            return;
        }
        let units: Vec<(i64, u64)> = self.units.iter().map(|unit| (unit.id, unit.generation)).collect();
        for restarting in &mut self.restarts {
            let Restarting { answers, waiting, .. } = restarting;
            waiting.retain(|&(place, unit, generation, request)| {
                if let Some(at) = late.iter().position(|&(u, g, r, _)| (u, g, r) == (unit, generation, request)) {
                    answers[place].1 = Some(late.remove(at).3);
                    false
                } else if !units.contains(&(unit, generation)) {
                    answers[place].1 = Some(Answer::no(GONE));
                    false
                } else {
                    true
                }
            });
        }
        let mut index = 0;
        while index < self.restarts.len() {
            if self.restarts[index].waiting.is_empty() {
                let done = self.restarts.remove(index);
                let reply = self.server_reply(Action::Restart, &done.server, answered(done.answers), true);
                let _ = done.reply.send(reply);
            } else if self.restarts[index].reply.is_closed() {
                // Whoever asked has gone (given up, or killed): the outcome is in the log as it happens
                self.restarts.remove(index);
            } else {
                index += 1;
            }
        }
    }

    /// Huragok closes: every restart still waiting for a check is answered, the servers still checking as not
    /// restarted ([`CLOSING`]: closing leaves each server running as it is, and its check's answer is never acted on).
    pub(super) fn restarts_closing(&mut self) {
        self.restarts_answered();
        for done in std::mem::take(&mut self.restarts) {
            let reply = self.server_reply(Action::Restart, &done.server, answered(done.answers), true);
            let _ = done.reply.send(reply);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_server_is_answered_as_its_check_went_and_one_still_checking_at_closing_as_not_restarted() {
        let answers = vec![
            ("Alpha".to_owned(), Some(Answer::yes(superintendent::CHECK_PASSED))),
            ("Bravo".to_owned(), Some(Answer::no("not restarted (manual restart): `dedicated check` found a problem"))),
            ("Charlie".to_owned(), None),
        ];
        let said = answered(answers);
        assert_eq!(said.iter().map(|a| (a.server.as_str(), a.ok)).collect::<Vec<_>>(), [("Alpha", true), ("Bravo", false), ("Charlie", false)]);
        assert_eq!(said[0].message, superintendent::CHECK_PASSED);
        assert!(said[2].message.starts_with("not restarted: Huragok closed before its `dedicated check` finished"), "{}", said[2].message);
    }
}
