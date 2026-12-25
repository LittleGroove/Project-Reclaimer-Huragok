//! One way out to Discord (X7, D5): every request the bot makes waits here, so it all keeps to Discord's limits. Ported
//! from the Python version's `outbox.py`, with what it learned; pure: the clock is passed in, and whoever runs it sends
//! what [`Outbox::next`] gives and hands back what came of it ([`Outbox::finished`]).
//!
//! - **Most urgent first**: alerts, then answers, moderation, status, chat; in order within each.
//! - **A job with a key replaces the one still waiting** with that key, in its place: only the newest status edit is
//!   ever sent, and an outage doesn't queue copies.
//! - **Each bucket (a channel, the DMs, the guild) has its own pace**: `gap` between its jobs, longer when Discord says
//!   its limit is used up; one job of a bucket at a time.
//! - **A "slow down" holds that bucket** (or everything, when it's about the whole bot) for as long as Discord says;
//!   other channels carry on. A wait longer than `long_wait` is kept to, and said.
//! - **No answer is tried again** at 5, 15, 30, 60 and 120 seconds, only its own bucket (its channel or route)
//!   waiting meanwhile: other channels, and every answer to someone in Discord (3 s to go), never wait on it (decided
//!   22 December 2026; a slow upload was the first case, audit 2026-12-07, C4). Then given up, but only
//!   once other posts are getting through, or after 6 hours.
//! - **A refusal is never tried again**: 10,000 of them in 10 minutes gets the computer's address banned. The guard
//!   ([`crate::guard`]) hears of each.
//! - **News that was only true for a while expires**, and isn't sent late.
//! - **Past 2,000 waiting, the least urgent goes.**

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::rest::{Call, Outcome};

/// How urgent a job is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// A server in trouble.
    Alert = 0,
    /// An interaction's answer: Discord gives 3 seconds.
    Answer = 1,
    /// Tickets and moderation.
    Moderation = 2,
    /// The status board, the presence, kept posts.
    Status = 3,
    /// The feed channels, tidying.
    Chat = 4,
}

/// Past this many waiting, the least urgent goes.
pub const MOST_WAITING: usize = 2000;
/// After each time Discord can't be reached.
pub const RETRY_WAITS: [Duration; 5] =
    [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30), Duration::from_secs(60), Duration::from_secs(120)];
/// A job that's failed this long while nothing else got through goes.
pub const KEEP_TRYING: Duration = Duration::from_secs(6 * 3600);
/// Discord: about 5 messages per 5 s per channel.
pub const DEFAULT_GAP: Duration = Duration::from_secs(1);
/// At most this many requests on their way at once (one per bucket).
pub const MOST_IN_FLIGHT: usize = 4;

/// A job, as it's put in.
pub struct Queued<T> {
    /// The request.
    pub call: Call,
    /// How urgent.
    pub priority: Priority,
    /// Its pace's bucket: `channel:<id>`, `dm`, `guild`, `interaction:<id>`.
    pub bucket: String,
    /// One job of a key waits at a time: the newest wins, in the place the first one waited.
    pub key: Option<String>,
    /// Its bucket's pace after it.
    pub gap: Duration,
    /// What it is, in words, for the log: never its path.
    pub what: String,
    /// What a refusal of it stops (the guard's target: `channel:<id>`, `members`, `threads`).
    pub tag: String,
    /// Only true until then: it isn't sent after that.
    pub expires: Option<Instant>,
    /// What's done with what comes of it.
    pub then: T,
}

impl<T> Queued<T> {
    /// A job with the usual pace and nothing else said.
    pub fn new(call: Call, priority: Priority, bucket: impl Into<String>, what: impl Into<String>, then: T) -> Queued<T> {
        Queued { call, priority, bucket: bucket.into(), key: None, gap: DEFAULT_GAP, what: what.into(), tag: String::new(), expires: None, then }
    }

    /// One of a key.
    pub fn keyed(mut self, key: impl Into<String>) -> Queued<T> {
        self.key = Some(key.into());
        self
    }

    /// A refusal of it stops this.
    pub fn tagged(mut self, tag: impl Into<String>) -> Queued<T> {
        self.tag = tag.into();
        self
    }

    /// Only true until then.
    pub fn until(mut self, expires: Instant) -> Queued<T> {
        self.expires = Some(expires);
        self
    }

    /// Its bucket's pace after it.
    pub fn gap(mut self, gap: Duration) -> Queued<T> {
        self.gap = gap;
        self
    }
}

/// A job waiting, or on its way.
pub struct Job<T> {
    /// Its number: the order it came in.
    pub number: u64,
    /// The request.
    pub call: Call,
    /// How urgent.
    pub priority: Priority,
    /// Its bucket.
    pub bucket: String,
    /// Its key.
    pub key: Option<String>,
    /// Its pace.
    pub gap: Duration,
    /// In words.
    pub what: String,
    /// The guard's target.
    pub tag: String,
    /// When it's no longer true.
    pub expires: Option<Instant>,
    /// What's done with what comes of it.
    pub then: T,
    tries: usize,
    failing_since: Option<Instant>,
}

/// What became of a job sent.
pub enum Verdict<T> {
    /// Done: what came back, and the job, for its `then`.
    Done(Job<T>, Outcome),
    /// Back in its place, to be tried again (a slow down, no answer): nothing to do. `long` when Discord asked for a
    /// wait longer than `long_wait`, with its seconds.
    Again {
        /// Seconds Discord asked for, when that's longer than `long_wait`.
        long: Option<f64>,
        /// What it was.
        what: String,
    },
    /// Given up after trying for a long while; its `then` hears of the failure.
    GaveUp(Job<T>, Outcome),
    /// Refused: never tried again; its `then` hears, and the guard.
    Refused(Job<T>, Outcome),
}

/// The outbox.
pub struct Outbox<T> {
    jobs: Vec<Job<T>>,
    numbers: u64,
    free_at: HashMap<String, Instant>,
    flying: HashSet<String>,
    paused_until: Option<Instant>,
    /// When something last got through.
    pub last_worked: Option<Instant>,
    /// Discord couldn't be reached, the last time anything tried.
    pub failing: bool,
    /// How many were dropped or given up on.
    pub dropped: u64,
    /// A wait longer than this many seconds is said (`[limits] wait_seconds`).
    pub long_wait: f64,
}

impl<T> Default for Outbox<T> {
    fn default() -> Outbox<T> {
        Outbox {
            jobs: Vec::new(),
            numbers: 0,
            free_at: HashMap::new(),
            flying: HashSet::new(),
            paused_until: None,
            last_worked: None,
            failing: false,
            dropped: 0,
            long_wait: 30.0,
        }
    }
}

impl<T> Outbox<T> {
    /// How many wait.
    pub fn waiting(&self) -> usize {
        self.jobs.len()
    }

    /// How many are on their way.
    pub fn in_flight(&self) -> usize {
        self.flying.len()
    }

    /// Closing: whether it's worth waiting until `deadline` for what's left, something on its way or a job whose
    /// channel is free by then. One whose channel isn't free in time isn't pushed through.
    pub fn draining(&self, now: Instant, deadline: Instant) -> bool {
        self.in_flight() > 0 || self.due(now).is_some_and(|due| due <= deadline)
    }

    /// The jobs waiting, most urgent first: for a test, or the GUI.
    pub fn listed(&self) -> Vec<(&str, Priority)> {
        let mut jobs: Vec<&Job<T>> = self.jobs.iter().collect();
        jobs.sort_by_key(|j| (j.priority, j.number));
        jobs.into_iter().map(|j| (j.what.as_str(), j.priority)).collect()
    }

    /// Whether a job of this key waits.
    pub fn has_key(&self, key: &str) -> bool {
        self.jobs.iter().any(|j| j.key.as_deref() == Some(key))
    }

    /// Whether a job with this tag waits.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.jobs.iter().any(|j| j.tag == tag)
    }

    /// How many jobs that are this (their `what`) wait.
    pub fn waiting_as(&self, what: &str) -> usize {
        self.jobs.iter().filter(|j| j.what == what).count()
    }

    /// A job in. With a key that's waiting, it takes that one's place (the newest wins). Returns what was dropped to
    /// make room, if anything.
    pub fn put(&mut self, new: Queued<T>) -> Option<String> {
        if let Some(key) = &new.key
            && let Some(job) = self.jobs.iter_mut().find(|j| j.key.as_deref() == Some(key))
        {
            job.call = new.call;
            job.what = new.what;
            job.then = new.then;
            job.gap = new.gap;
            job.tag = new.tag;
            job.expires = new.expires;
            return None;
        }
        self.numbers += 1;
        self.jobs.push(Job {
            number: self.numbers,
            call: new.call,
            priority: new.priority,
            bucket: new.bucket,
            key: new.key,
            gap: new.gap,
            what: new.what,
            tag: new.tag,
            expires: new.expires,
            then: new.then,
            tries: 0,
            failing_since: None,
        });
        if self.jobs.len() > MOST_WAITING {
            let last = self.jobs.iter().enumerate().max_by_key(|(_, j)| (j.priority, j.number)).map(|(i, _)| i)?;
            let gone = self.jobs.remove(last);
            self.dropped += 1;
            return Some(gone.what);
        }
        None
    }

    /// The most urgent job whose bucket is free, taken out to be sent (its bucket busy until it's [`Outbox::finished`]).
    /// A job past its time is dropped on the way, and said in `expired`.
    pub fn next(&mut self, now: Instant, expired: &mut Vec<String>) -> Option<Job<T>> {
        if self.paused_until.is_some_and(|until| now < until) || self.flying.len() >= MOST_IN_FLIGHT {
            return None;
        }
        loop {
            let pick = self
                .jobs
                .iter()
                .enumerate()
                .filter(|(_, j)| !self.flying.contains(&j.bucket) && self.free_at.get(&j.bucket).is_none_or(|at| *at <= now))
                .min_by_key(|(_, j)| (j.priority, j.number))
                .map(|(i, _)| i)?;
            let job = self.jobs.remove(pick);
            if job.expires.is_some_and(|until| now > until) {
                expired.push(job.what);
                continue; // "come and fill it", hours late after an outage
            }
            self.flying.insert(job.bucket.clone());
            return Some(job);
        }
    }

    /// When the next job could go, if any is waiting: now, or when its bucket (or everything) is free again.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        if self.jobs.is_empty() {
            return None;
        }
        let free = self
            .jobs
            .iter()
            .filter(|j| !self.flying.contains(&j.bucket))
            .map(|j| self.free_at.get(&j.bucket).copied().unwrap_or(now).max(now))
            .min()?;
        Some(self.paused_until.map_or(free, |until| free.max(until)))
    }

    /// What came of a job sent.
    pub fn finished(&mut self, mut job: Job<T>, outcome: Outcome, now: Instant) -> Verdict<T> {
        self.flying.remove(&job.bucket);
        match &outcome {
            Outcome::Done { remaining, reset_after, .. } => {
                self.last_worked = Some(now);
                self.failing = false;
                let mut gap = job.gap;
                if *remaining == Some(0)
                    && let Some(reset) = reset_after.filter(|r| *r > 0.0)
                {
                    gap = gap.max(Duration::from_secs_f64(reset.min(3600.0)));
                }
                self.free_at.insert(job.bucket.clone(), now + gap);
                Verdict::Done(job, outcome)
            }
            Outcome::SlowDown { retry_after, everything } => {
                let wait = Duration::from_secs_f64(retry_after.clamp(0.0, 86_400.0));
                if *everything {
                    self.paused_until = Some(now + wait);
                } else {
                    self.free_at.insert(job.bucket.clone(), now + wait);
                }
                let long = (*retry_after > self.long_wait).then_some(*retry_after);
                let what = job.what.clone();
                self.again(job);
                Verdict::Again { long, what }
            }
            Outcome::Unreachable(_) => {
                job.tries += 1;
                let since = *job.failing_since.get_or_insert(now);
                self.failing = true;
                if job.tries > RETRY_WAITS.len() {
                    let others_got_through = self.last_worked.is_some_and(|at| at > since);
                    if others_got_through || now.duration_since(since) > KEEP_TRYING {
                        self.dropped += 1;
                        return Verdict::GaveUp(job, outcome);
                    }
                    // Nobody's fault while nothing gets through: others of its priority go first in case it's only this one
                    self.numbers += 1;
                    job.number = self.numbers;
                }
                // Its own bucket waits, never everything: one channel's trouble (a slow upload, a 5xx) never holds the
                // other channels or an answer, which Discord gives 3 s (decided 22 December 2026)
                let wait = RETRY_WAITS[job.tries.min(RETRY_WAITS.len()) - 1];
                self.free_at.insert(job.bucket.clone(), now + wait);
                let what = job.what.clone();
                self.again(job);
                Verdict::Again { long: None, what }
            }
            Outcome::Fetched(_) => {
                self.last_worked = Some(now);
                self.failing = false;
                self.free_at.insert(job.bucket.clone(), now + job.gap);
                Verdict::Done(job, outcome)
            }
            Outcome::Refused { .. } | Outcome::BadToken(_) => Verdict::Refused(job, outcome),
        }
    }

    /// Back in its place; unless a newer one with its key came meanwhile, which is what's wanted now.
    fn again(&mut self, job: Job<T>) {
        if job.key.as_ref().is_none_or(|key| !self.jobs.iter().any(|other| other.key.as_ref() == Some(key))) {
            self.jobs.push(job);
        }
    }

    /// Everything waiting taken out (the bot switched off): what each was, for its `then` to hear.
    pub fn clear(&mut self) -> Vec<Job<T>> {
        self.free_at.clear();
        self.paused_until = None;
        std::mem::take(&mut self.jobs)
    }

    /// Jobs of a bucket taken out (a channel the bot's been refused): what each was.
    pub fn drop_bucket(&mut self, bucket: &str) -> Vec<Job<T>> {
        let (gone, kept): (Vec<Job<T>>, Vec<Job<T>>) = std::mem::take(&mut self.jobs).into_iter().partition(|j| j.bucket == bucket);
        self.jobs = kept;
        gone
    }

    /// How long until everything may go again, if Discord paused it all.
    pub fn paused(&self, now: Instant) -> Option<Duration> {
        self.paused_until.filter(|until| *until > now).map(|until| until - now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rest::{Call, Method};

    fn job(what: &str, priority: Priority, bucket: &str) -> Queued<u32> {
        Queued::new(Call::new(Method::Post, format!("channels/{bucket}/messages"), None), priority, bucket, what, 0)
    }

    fn done() -> Outcome {
        Outcome::Done { status: 200, data: serde_json::Value::Null, remaining: None, reset_after: None }
    }

    fn take_all(outbox: &mut Outbox<u32>, now: Instant) -> Vec<String> {
        let mut out = Vec::new();
        let mut expired = Vec::new();
        while let Some(job) = outbox.next(now, &mut expired) {
            out.push(job.what.clone());
            outbox.finished(job, done(), now);
        }
        out
    }

    #[test]
    fn stopping_sends_what_it_can_in_the_time_it_has() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        let ten_minutes = Duration::from_secs(600);
        outbox.put(job("a1", Priority::Status, "a").gap(ten_minutes));
        outbox.put(job("a2", Priority::Status, "a").gap(ten_minutes));
        outbox.put(job("b", Priority::Status, "b"));
        let deadline = now + Duration::from_secs(5);
        assert!(outbox.draining(now, deadline));
        assert_eq!(take_all(&mut outbox, now), ["a1", "b"]);
        assert!(!outbox.draining(now, deadline), "a2's channel isn't free for ten minutes: it isn't pushed through");
        assert_eq!(outbox.listed().len(), 1, "and it's still waiting");
    }

    #[test]
    fn the_most_urgent_goes_first_in_order_within_each() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("chat", Priority::Chat, "a"));
        outbox.put(job("status", Priority::Status, "b"));
        outbox.put(job("alert", Priority::Alert, "c"));
        outbox.put(job("answer 1", Priority::Answer, "d"));
        outbox.put(job("answer 2", Priority::Answer, "e"));
        assert_eq!(take_all(&mut outbox, now), ["alert", "answer 1", "answer 2", "status", "chat"]);
    }

    #[test]
    fn a_keyed_job_takes_the_waiting_ones_place_and_only_the_newest_is_sent() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("board 1", Priority::Status, "a").keyed("board"));
        outbox.put(job("other", Priority::Status, "b"));
        outbox.put(job("board 2", Priority::Status, "a").keyed("board"));
        assert_eq!(take_all(&mut outbox, now), ["board 2", "other"], "in the first one's place");
    }

    #[test]
    fn each_channel_keeps_its_own_pace_and_one_at_a_time() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("a1", Priority::Status, "a"));
        outbox.put(job("a2", Priority::Status, "a"));
        outbox.put(job("b1", Priority::Status, "b"));
        let mut expired = Vec::new();
        let first = outbox.next(now, &mut expired).unwrap();
        assert_eq!(first.what, "a1");
        assert_eq!(outbox.next(now, &mut expired).unwrap().what, "b1", "a1's channel is busy: b goes");
        assert!(outbox.next(now, &mut expired).is_none());
        outbox.finished(first, Outcome::Done { status: 200, data: serde_json::Value::Null, remaining: Some(0), reset_after: Some(2.5) }, now);
        assert!(outbox.next(now + Duration::from_secs(2), &mut expired).is_none(), "its limit used up: 2.5 s, over the usual 1 s");
        assert_eq!(outbox.next(now + Duration::from_millis(2600), &mut expired).unwrap().what, "a2");
    }

    #[test]
    fn a_slow_down_holds_its_channel_and_a_global_one_everything() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("a1", Priority::Status, "a"));
        outbox.put(job("b1", Priority::Status, "b"));
        let mut expired = Vec::new();
        let a1 = outbox.next(now, &mut expired).unwrap();
        match outbox.finished(a1, Outcome::SlowDown { retry_after: 10.0, everything: false }, now) {
            Verdict::Again { long, .. } => assert_eq!(long, None),
            _ => panic!("tried again"),
        }
        assert_eq!(outbox.next(now, &mut expired).unwrap().what, "b1", "other channels carry on");
        assert!(outbox.next(now + Duration::from_secs(9), &mut expired).is_none());
        let a1 = outbox.next(now + Duration::from_secs(10), &mut expired).unwrap();
        match outbox.finished(a1, Outcome::SlowDown { retry_after: 90.0, everything: true }, now) {
            Verdict::Again { long, .. } => assert_eq!(long, Some(90.0), "a long wait is said"),
            _ => panic!("tried again"),
        }
        outbox.put(job("c1", Priority::Alert, "c"));
        assert!(outbox.next(now + Duration::from_secs(60), &mut expired).is_none(), "everything waits");
        assert_eq!(outbox.next(now + Duration::from_secs(91), &mut expired).unwrap().what, "c1");
    }

    #[test]
    fn no_answer_is_tried_again_further_apart_and_given_up_only_once_others_get_through() {
        let mut outbox = Outbox::default();
        let start = Instant::now();
        let mut now = start;
        outbox.put(job("stuck", Priority::Status, "a"));
        let mut expired = Vec::new();
        for wait in RETRY_WAITS {
            let stuck = outbox.next(now, &mut expired).expect("tried again");
            assert!(matches!(outbox.finished(stuck, Outcome::Unreachable("down".into()), now), Verdict::Again { .. }));
            assert!(outbox.next(now + wait - Duration::from_millis(1), &mut expired).is_none(), "{wait:?}");
            now += wait;
        }
        // Nothing else got through: it's nobody's fault, and it stays
        let stuck = outbox.next(now, &mut expired).unwrap();
        assert!(matches!(outbox.finished(stuck, Outcome::Unreachable("down".into()), now), Verdict::Again { .. }));
        now += RETRY_WAITS[4];
        // Something else gets through: then it's this one, and it goes
        outbox.put(job("fine", Priority::Alert, "b"));
        let fine = outbox.next(now, &mut expired).unwrap();
        outbox.finished(fine, done(), now);
        let stuck = outbox.next(now + Duration::from_secs(1), &mut expired).unwrap();
        assert!(matches!(outbox.finished(stuck, Outcome::Unreachable("down".into()), now), Verdict::GaveUp(..)));
        assert_eq!(outbox.waiting(), 0);
    }

    #[test]
    fn a_request_that_didnt_go_holds_its_own_channel_never_an_answer_or_another_channel() {
        // Audit 2026-12-07, C4: a film still uploading when its time ran out paused everything, answers too (Discord
        // gives them 3 s), at 5, 15, 30, 60 and 120 s; decided 22 December 2026: any request that wasn't
        // answered (a channel's 5xx, a slow one) holds its own bucket alone
        let film = crate::rest::File::new("game.film", vec![0u8; 1024]);
        let with_files = Call::new(Method::Post, "channels/4006/messages", None).with_files(vec![film]);
        let plain = Call::new(Method::Post, "channels/4006/messages", None);
        for call in [with_files, plain] {
            let mut outbox: Outbox<u32> = Outbox::default();
            let now = Instant::now();
            outbox.put(Queued::new(call, Priority::Status, "channel:4006", "games-report", 0));
            let mut expired = Vec::new();
            let sent = outbox.next(now, &mut expired).unwrap();
            assert!(matches!(outbox.finished(sent, Outcome::Unreachable("Discord didn't answer in time".into()), now), Verdict::Again { .. }));
            outbox.put(job("an answer", Priority::Answer, "interaction:9"));
            outbox.put(job("another channel", Priority::Chat, "channel:4007"));
            assert_eq!(take_all(&mut outbox, now + Duration::from_secs(1)), ["an answer", "another channel"], "nothing else held");
            assert!(outbox.next(now + RETRY_WAITS[0] - Duration::from_millis(1), &mut expired).is_none(), "its own channel waits");
            assert!(outbox.next(now + RETRY_WAITS[0], &mut expired).is_some(), "then it's tried again");
            assert_eq!(outbox.paused(now), None, "nothing paused");
        }
    }

    #[test]
    fn a_refusal_is_never_tried_again() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("refused", Priority::Status, "a"));
        let mut expired = Vec::new();
        let it = outbox.next(now, &mut expired).unwrap();
        let refused = Outcome::Refused { status: 403, code: 50001, text: "Missing Access (403)".into() };
        assert!(matches!(outbox.finished(it, refused, now), Verdict::Refused(..)));
        assert_eq!(outbox.waiting(), 0);
    }

    #[test]
    fn news_that_was_true_for_a_while_isnt_sent_late_and_past_two_thousand_the_least_urgent_goes() {
        let mut outbox = Outbox::default();
        let now = Instant::now();
        outbox.put(job("come and fill it", Priority::Status, "a").until(now + Duration::from_secs(60)));
        let mut expired = Vec::new();
        assert!(outbox.next(now + Duration::from_secs(61), &mut expired).is_none());
        assert_eq!(expired, ["come and fill it"]);
        for n in 0..MOST_WAITING {
            outbox.put(job(&format!("status {n}"), Priority::Status, &format!("c{n}")));
        }
        assert_eq!(outbox.put(job("chat", Priority::Chat, "z")).as_deref(), Some("chat"), "the least urgent goes");
        assert_eq!(outbox.put(job("alert", Priority::Alert, "y")).as_deref(), Some(&*format!("status {}", MOST_WAITING - 1)));
        assert_eq!(outbox.waiting(), MOST_WAITING);
    }
}
