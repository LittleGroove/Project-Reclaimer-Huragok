//! Each server's outbox (the Python version's `players/outbox.py`): Vergil's jobs for that server's console, carried
//! out one at a time, in order, by a task of its own, so a frozen server holds up only itself
//! (`test_two_frozen_servers_hold_up_neither_a_ban_nor_the_commands`):
//!
//! - **0.25 s between jobs**, a job given up after 60 s (each command's own wait is the console client's 10 s, but
//!   `state save`'s, which answers once the game is on disk: 30 s, as a restart waits for it);
//! - **200 waiting at most**, the oldest dropped;
//! - **one job of a key waiting at a time** (a sweep never stacks another look on one still waiting);
//! - **never sent twice:** a command with no answer in time may still run, so it's answered as such ([`vergil::Answer::NoReply`])
//!   and its echo is still waited for; one never sent (not connected, the job dropped, a command before it refused) is
//!   [`vergil::Answer::NotSent`].
//!
//! Every job's answers go back to the fleet's loop (`Msg::VergilDone`), whatever became of it: as Huragok closes too,
//! where the jobs still waiting when [`Outbox::stop`] is called reach Vergil through the close
//! (`Fleet::closing_answered`), so their echo marks are taken back.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rcon::Rcon;
use tokio::sync::Notify;
use vergil::{Answer, Job};

use crate::unit::Msg;

/// Jobs waiting at most; past it the oldest is dropped.
pub const MOST: usize = 200;
/// Between jobs.
pub const PACE: Duration = Duration::from_millis(250);
/// A job is given up after this long.
pub const JOB_LIMIT: Duration = Duration::from_secs(60);

/// One server's outbox.
pub struct Outbox {
    jobs: Mutex<VecDeque<Job>>,
    wake: Notify,
    stopping: AtomicBool,
    tx: Sender<Msg>,
}

fn not_sent(job: &Job, why: &str) -> Vec<Answer> {
    job.lines.iter().map(|_| Answer::NotSent(why.to_owned())).collect()
}

impl Outbox {
    /// An outbox whose answers go to `tx`.
    pub fn new(tx: Sender<Msg>) -> Arc<Outbox> {
        Arc::new(Outbox { jobs: Mutex::new(VecDeque::new()), wake: Notify::new(), stopping: AtomicBool::new(false), tx })
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, VecDeque<Job>> {
        self.jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn answer(&self, job: &Job, answers: Vec<Answer>) {
        let _ = self.tx.send(Msg::VergilDone { ticket: job.ticket, answers });
    }

    /// A job waits its turn. One of the same key waiting already: this one isn't sent. Too many waiting: the oldest
    /// goes.
    pub fn push(&self, job: Job) {
        let mut jobs = self.jobs();
        if job.key.is_some() && jobs.iter().any(|waiting| waiting.key == job.key) {
            drop(jobs);
            self.answer(&job, not_sent(&job, "one of these waits already"));
            return;
        }
        jobs.push_back(job);
        let dropped = if jobs.len() > MOST { jobs.pop_front() } else { None };
        drop(jobs);
        if let Some(dropped) = dropped {
            self.answer(&dropped, not_sent(&dropped, "the server's outbox was full: the oldest was dropped"));
        }
        self.wake.notify_one();
    }

    /// No more jobs: what waits is answered as never sent.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let waiting: Vec<Job> = self.jobs().drain(..).collect();
        for job in waiting {
            self.answer(&job, not_sent(&job, "Huragok stopped talking to this server"));
        }
        self.wake.notify_one();
    }

    /// Carries out the jobs, one at a time, until stopped.
    pub async fn run(self: Arc<Outbox>, rcon: Rcon) {
        loop {
            if self.stopping.load(Ordering::SeqCst) {
                return;
            }
            let next = self.jobs().pop_front();
            let Some(job) = next else {
                self.wake.notified().await;
                continue;
            };
            let answers = match tokio::time::timeout(JOB_LIMIT, carry_out(&rcon, &job)).await {
                Ok(answers) => answers,
                Err(_) => job.lines.iter().map(|_| Answer::NoReply("the job ran past its minute".to_owned())).collect(),
            };
            self.answer(&job, answers);
            tokio::time::sleep(PACE).await;
        }
    }
}

/// One job's commands, in order.
async fn carry_out(rcon: &Rcon, job: &Job) -> Vec<Answer> {
    let mut answers = Vec::with_capacity(job.lines.len());
    let mut stopped = false;
    for line in &job.lines {
        if stopped {
            answers.push(Answer::NotSent("a command before it was refused".to_owned()));
            continue;
        }
        // What's said in game never names this computer or its account (decided 24 December 2026): `say`'s words and
        // `tell`'s, after the player it's for
        let said = match line.word.as_str() {
            "say" => Some(0),
            "tell" => Some(1),
            _ => None,
        };
        let hidden: Vec<String> = line
            .args
            .iter()
            .enumerate()
            .map(|(at, arg)| if Some(at) == said { process::private::hide(arg).into_owned() } else { arg.clone() })
            .collect();
        let args: Vec<&str> = hidden.iter().map(String::as_str).collect();
        // `state save` (`!savegame`) answers only once the game is on disk: the restart's own wait (D41, P2)
        let saving = line.word == "state" && args.first() == Some(&"save");
        let sent = if saving {
            rcon.command_within(&line.word, &args, line.by.as_deref(), superintendent::SAVE_WAIT).await
        } else {
            rcon.command(&line.word, &args, line.by.as_deref()).await
        };
        let answer = match sent {
            Ok(reply) => Answer::Reply { ok: reply.ok, text: reply.text, data: reply.data },
            // Sent, with no reply in time or before the connection went: it may have run (rcon's three results, P4)
            Err(error) if error.may_have_run() => Answer::NoReply(error.to_string()),
            Err(error) => Answer::NotSent(error.to_string()),
        };
        stopped = job.stop_on_refusal && !matches!(answer, Answer::Reply { ok: true, .. });
        answers.push(answer);
    }
    answers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(ticket: u64, key: Option<&str>) -> Job {
        Job { server: 1, ticket, key: key.map(str::to_owned), lines: vec![vergil::Line::new("players", &[], None)], stop_on_refusal: false }
    }

    fn dropped(rx: &std::sync::mpsc::Receiver<Msg>) -> Vec<u64> {
        rx.try_iter()
            .filter_map(|msg| match msg {
                Msg::VergilDone { ticket, answers } if matches!(answers[0], Answer::NotSent(_)) => Some(ticket),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn one_job_of_a_key_waits_at_a_time_and_past_two_hundred_the_oldest_goes() {
        let (tx, rx) = std::sync::mpsc::channel();
        let outbox = Outbox::new(tx);
        outbox.push(job(1, Some("bans")));
        outbox.push(job(2, Some("bans")));
        assert_eq!(dropped(&rx), [2], "one waits already: never stacked");
        for ticket in 3..(3 + MOST as u64) {
            outbox.push(job(ticket, None));
        }
        assert_eq!(dropped(&rx), [1], "the oldest dropped, answered as never sent");
        outbox.stop();
        assert_eq!(dropped(&rx).len(), MOST, "what waits is answered as never sent when it stops");
    }
}
