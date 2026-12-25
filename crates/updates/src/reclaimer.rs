//! Project Reclaimer's own releases (B4, D25; the Python version's `updates/program.py`, hands off since 0.7.0). Each
//! server installs its own releases, its `auto_update` (its dedicated.toml) the one switch: Huragok never downloads a
//! program or puts one in place. What it does:
//!
//! - **Looks** at GitHub every [`LOOK_EVERY`] for the newest release, and learns one from a server that put it in
//!   itself (`[update] Project Reclaimer X is in place`).
//! - **Restarts the self-updating servers behind it**, after their game or when they're empty as
//!   `restarts.reclaimer_update` says (both after the game by default): each installs the release as it starts, instead
//!   of having its game cut at its own hourly look. Players are told why: [`REASON`]. Once per server and release; not
//!   one that started after the release was seen and whose own updater looked then (a restart wouldn't help: warned
//!   as overdue instead); called off when the server caught up by itself or the release was pulled.
//! - **Moves a server off its old program file:** after a self-update the program's own supervisor, the process
//!   Huragok started, keeps running from the renamed old file. Once it's restarted the old file is removed while it's
//!   stopped ([`OLD_FILE_JOB`]).
//! - **Warns** (`warnings::checks::releases`): pinned by its own file, overdue, still on the old file.
//!
//! Pure: what GitHub and the servers say comes in, the restarts to plan or call off go out.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::github::Release;
use crate::version;

/// How often GitHub is asked (the Python version's `check_minutes`).
pub const LOOK_EVERY: Duration = Duration::from_secs(15 * 60);
/// The first look, once the servers' consoles have said their versions.
pub const FIRST_LOOK: Duration = Duration::from_secs(30);
/// Why a server restarts for a release, as its players and its history read it (D25).
pub const REASON: &str = "a Project Reclaimer update came out";
/// The job that removes the program file a self-update left, while the server is stopped.
pub const OLD_FILE_JOB: &str = "program-old";

/// The newest release, as Huragok knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newest {
    /// Its version.
    pub version: String,
    /// When it came out (GitHub's word), else when Huragok first saw it (seconds since 1970).
    pub out: i64,
    /// Its page.
    pub page: String,
}

/// One server as the release restarts need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// Its id.
    pub id: i64,
    /// Its own file's `auto_update`.
    pub auto_update: bool,
    /// The version it runs, as its console or status.json says it.
    pub version: Option<String>,
    /// Running, started from here: a restart can be planned.
    pub up: bool,
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Plan its restart for this release (when the setting says), with [`REASON`].
    Restart {
        /// The server.
        server: i64,
        /// The release.
        version: String,
    },
    /// Its restart for a release isn't needed any more (it caught up, or the release was pulled): called off.
    CallOff {
        /// The server.
        server: i64,
    },
    /// It updated itself and its supervisor runs from the old file: restart it (when the setting says), the old file
    /// removed while it's stopped.
    OffTheOldFile {
        /// The server.
        server: i64,
        /// The release it's on now.
        version: String,
    },
}

/// What's said once in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// GitHub's newest went back: the release was pulled.
    Pulled {
        /// The pulled release.
        pulled: String,
        /// The newest now.
        newest: String,
    },
    /// A new release is out.
    Out {
        /// Its version.
        version: String,
    },
}

/// The releases and each server's place among them.
#[derive(Clone, Debug, Default)]
pub struct Reclaimer {
    newest: Option<Newest>,
    order: u64,
    seen_order: HashMap<String, u64>,
    started_order: HashMap<i64, u64>,
    looked_at_start: HashSet<i64>,
    restarting: HashMap<i64, String>,
    failed: HashMap<i64, String>,
    behind_since: HashMap<i64, i64>,
    updated_itself: HashSet<i64>,
    old_file: HashMap<i64, (String, i64)>,
    announced: Option<String>,
}

fn behind(mine: Option<&str>, newest: &str) -> bool {
    mine.is_some_and(|mine| version::newer(newest, mine))
}

impl Reclaimer {
    /// The newest release known.
    pub fn newest(&self) -> Option<&Newest> {
        self.newest.as_ref()
    }

    /// The release a server restarts for, if one.
    pub fn restarting(&self, server: i64) -> Option<&str> {
        self.restarting.get(&server).map(String::as_str)
    }

    /// What its own update said when it failed, if it did.
    pub fn failed(&self, server: i64) -> Option<&str> {
        self.failed.get(&server).map(String::as_str)
    }

    /// When it was first seen behind the newest.
    pub fn behind_since(&self, server: i64) -> Option<i64> {
        self.behind_since.get(&server).copied()
    }

    /// The release it updated itself to and since when, while it still runs from the old file.
    pub fn old_file(&self, server: i64) -> Option<(&str, i64)> {
        self.old_file.get(&server).map(|(version, since)| (version.as_str(), *since))
    }

    fn next(&mut self) -> u64 {
        self.order += 1;
        self.order
    }

    /// GitHub's latest release (with a program in it). Even when it goes back: the restarts planned for a pulled one
    /// are called off.
    pub fn release(&mut self, release: &Release, now: i64) -> (Vec<Said>, Vec<Do>) {
        let (mut said, mut done) = (Vec::new(), Vec::new());
        if version::key(&release.version).is_err() {
            return (said, done);
        }
        let before = self.newest.clone();
        if let Some(before) = &before
            && version::newer(&before.version, &release.version)
        {
            let pulled = before.version.clone();
            said.push(Said::Pulled { pulled: pulled.clone(), newest: release.version.clone() });
            let calling_off: Vec<i64> = self.restarting.iter().filter(|(_, v)| **v == pulled).map(|(id, _)| *id).collect();
            for server in calling_off {
                self.restarting.remove(&server);
                done.push(Do::CallOff { server });
            }
            self.seen_order.remove(&pulled);
            if self.announced.as_deref() == Some(pulled.as_str()) {
                self.announced = None;
            }
        }
        let same = before.as_ref().is_some_and(|b| version::same(&b.version, &release.version));
        if !same {
            let order = self.next();
            self.seen_order.entry(release.version.clone()).or_insert(order);
        }
        let out = release.published.or(before.as_ref().filter(|_| same).map(|b| b.out)).unwrap_or(now);
        self.newest = Some(Newest { version: release.version.clone(), out, page: release.page.clone() });
        (said, done)
    }

    /// A server said it put `version` in itself (`[update] Project Reclaimer X is in place`): its supervisor now runs
    /// from the old file, and the others behind it follow.
    pub fn updating(&mut self, server: i64, version: Option<&str>, now: i64) {
        self.updated_itself.insert(server);
        self.failed.remove(&server);
        if let Some(version) = version.filter(|v| version::key(v).is_ok())
            && self.newest.as_ref().is_none_or(|newest| version::newer(version, &newest.version))
        {
            let order = self.next();
            self.seen_order.entry(version.to_string()).or_insert(order);
            self.newest = Some(Newest { version: version.to_string(), out: now, page: String::new() });
        }
    }

    /// Huragok started its program: its own updater looks as it starts.
    pub fn started(&mut self, server: i64) {
        let order = self.next();
        self.started_order.insert(server, order);
        self.looked_at_start.remove(&server);
    }

    /// What its own updater said at its start: on (it looked), or not (`said`, its words).
    pub fn self_update(&mut self, server: i64, on: bool, said: &str) {
        if on {
            self.looked_at_start.insert(server);
            self.failed.remove(&server);
        } else {
            self.looked_at_start.remove(&server);
            self.failed.insert(server, said.trim_end_matches('.').to_string());
        }
    }

    /// Its own update failed (it tries again in an hour): said, and overdue at once.
    pub fn update_failed(&mut self, server: i64, reason: &str) {
        self.failed.insert(server, reason.trim_end_matches('.').to_string());
    }

    /// Its console signed in, giving its version: a restart it no longer needs is called off; one that updated itself
    /// is moved off its old program file.
    pub fn connected(&mut self, server: i64, version: Option<&str>, now: i64) -> Vec<Do> {
        let mut done = Vec::new();
        if let (Some(release), Some(mine)) = (self.restarting.get(&server).cloned(), version)
            && !behind(Some(mine), &release)
        {
            self.restarting.remove(&server);
            done.push(Do::CallOff { server });
        }
        if self.updated_itself.remove(&server)
            && let Some(mine) = version
        {
            self.old_file.insert(server, (mine.to_string(), now));
            done.push(Do::OffTheOldFile { server, version: mine.to_string() });
        }
        done
    }

    /// The old program file is gone (its job ran, or it was started afresh): its warning goes.
    pub fn off_the_old_file(&mut self, server: i64) {
        self.old_file.remove(&server);
    }

    /// A release restart couldn't be planned: tried again at the next review.
    pub fn not_planned(&mut self, server: i64) {
        self.restarting.remove(&server);
    }

    /// Whether this release hasn't been said yet (said once each).
    pub fn announce(&mut self) -> Option<Said> {
        let newest = self.newest.as_ref()?;
        if self.announced.as_deref() == Some(newest.version.as_str()) {
            return None;
        }
        self.announced = Some(newest.version.clone());
        Some(Said::Out { version: newest.version.clone() })
    }

    /// Every server against the newest release: the self-updating ones behind it, up and restartable, restarted once
    /// each for it. Also keeps when each was first seen behind.
    pub fn review(&mut self, servers: &[Server], now: i64) -> Vec<Do> {
        let mut done = Vec::new();
        let Some(newest) = self.newest.clone() else { return done };
        let seen = self.seen_order.get(&newest.version).copied();
        for server in servers {
            if behind(server.version.as_deref(), &newest.version) {
                self.behind_since.entry(server.id).or_insert(now);
            } else {
                self.behind_since.remove(&server.id);
            }
            if !server.auto_update || !server.up || !behind(server.version.as_deref(), &newest.version) {
                continue;
            }
            if self.restarting.get(&server.id) == Some(&newest.version) {
                continue;
            }
            // It looked itself as it started, after the release was seen: a restart won't help (overdue instead)
            if seen.is_some_and(|seen| self.started_order.get(&server.id).is_some_and(|started| *started > seen))
                && self.looked_at_start.contains(&server.id)
            {
                continue;
            }
            self.restarting.insert(server.id, newest.version.clone());
            done.push(Do::Restart { server: server.id, version: newest.version.clone() });
        }
        done
    }

    /// A server is forgotten (its folder gone).
    pub fn forget(&mut self, server: i64) {
        self.started_order.remove(&server);
        self.looked_at_start.remove(&server);
        self.restarting.remove(&server);
        self.failed.remove(&server);
        self.behind_since.remove(&server);
        self.updated_itself.remove(&server);
        self.old_file.remove(&server);
    }
}

/// The newest release with a server program in it, from `/releases/latest` (`project-reclaimer…`); `None` when it
/// has none.
pub fn with_a_program(release: Option<Release>) -> Option<Release> {
    release.filter(|release| release.assets.iter().any(|asset| asset.name.to_lowercase().starts_with("project-reclaimer")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::Asset;

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            page: format!("https://github.com/p/r/releases/tag/v{version}"),
            notes: String::new(),
            beta: false,
            published: Some(1_000),
            assets: vec![Asset { name: format!("project-reclaimer-dedicated-v{version}.exe"), url: "u".into(), size: None, digest: None }],
        }
    }

    fn server(id: i64, auto_update: bool, version: &str) -> Server {
        Server { id, auto_update, version: Some(version.into()), up: true }
    }

    #[test]
    fn self_updating_servers_behind_a_release_restart_once_each_and_pinned_ones_never() {
        // test_program_handsoff.py::test_servers_that_update_themselves_are_left_to_it, ::test_a_stopped_pinned_…
        let mut r = Reclaimer::default();
        r.release(&release("0.10.13"), 2_000);
        let servers = [server(1, true, "0.10.12"), server(2, false, "0.10.12"), server(3, true, "0.10.13"), Server { up: false, ..server(4, true, "0.10.12") }];
        assert_eq!(r.review(&servers, 2_000), [Do::Restart { server: 1, version: "0.10.13".into() }]);
        assert_eq!(r.review(&servers, 2_060), [], "once per release");
        assert_eq!(r.restarting(1), Some("0.10.13"));
        assert_eq!(r.behind_since(2), Some(2_000), "the pinned one is behind, for its warning");
        assert_eq!(r.behind_since(3), None);
        assert_eq!(r.announce(), Some(Said::Out { version: "0.10.13".into() }));
        assert_eq!(r.announce(), None, "said once");
    }

    #[test]
    fn every_instance_of_one_install_restarts_for_a_release_each_on_its_own() {
        // D48: one program for every server of one install; each restarts after its own game, its own restart
        let mut r = Reclaimer::default();
        r.release(&release("0.10.13"), 2_000);
        let instances = [server(1, true, "0.10.12"), server(2, true, "0.10.12"), server(3, true, "0.10.12")];
        let done = r.review(&instances, 2_000);
        assert_eq!(done.len(), 3, "{done:?}");
        // One that put it in itself teaches the others nothing new: they still restart onto the program's new file
        r.updating(1, Some("0.10.13"), 2_010);
        assert_eq!(r.connected(1, Some("0.10.13"), 2_020), [Do::CallOff { server: 1 }, Do::OffTheOldFile { server: 1, version: "0.10.13".into() }]);
        assert_eq!(r.restarting(2), Some("0.10.13"));
        assert_eq!(r.restarting(3), Some("0.10.13"));
    }

    #[test]
    fn a_server_that_caught_up_by_itself_has_its_restart_called_off() {
        let mut r = Reclaimer::default();
        r.release(&release("0.10.13"), 2_000);
        r.review(&[server(1, true, "0.10.12")], 2_000);
        assert_eq!(r.connected(1, Some("0.10.12"), 2_010), [], "still behind: still restarting");
        assert_eq!(r.connected(1, Some("0.10.13"), 2_020), [Do::CallOff { server: 1 }]);
        assert_eq!(r.restarting(1), None);
    }

    #[test]
    fn a_pulled_releases_restarts_are_called_off() {
        // test_updates.py::test_a_pulled_releases_restarts_are_called_off
        let mut r = Reclaimer::default();
        r.release(&release("0.9.20"), 1_000);
        r.release(&release("0.9.21"), 1_500);
        let restarts = r.review(&[server(1, true, "0.9.20"), server(2, true, "0.9.20")], 1_500);
        assert_eq!(restarts.len(), 2);
        let (said, done) = r.release(&release("0.9.20"), 1_600);
        assert_eq!(said, [Said::Pulled { pulled: "0.9.21".into(), newest: "0.9.20".into() }]);
        let mut called_off: Vec<i64> = done.iter().map(|d| match d { Do::CallOff { server } => *server, _ => 0 }).collect();
        called_off.sort_unstable();
        assert_eq!(called_off, [1, 2]);
        assert_eq!(r.review(&[server(1, true, "0.9.20")], 1_700), [], "nobody is behind 0.9.20");
    }

    #[test]
    fn one_that_started_after_the_release_and_looked_then_isnt_restarted_for_it() {
        let mut r = Reclaimer::default();
        r.release(&release("0.10.13"), 1_000);
        r.started(1);
        r.self_update(1, true, "[update] automatic updates: checking now and hourly");
        assert_eq!(r.review(&[server(1, true, "0.10.12")], 1_100), [], "it looked as it started: overdue, not restarted");
        r.started(2); // its own updater said nothing (turned on since): it never looked
        assert_eq!(r.review(&[server(2, true, "0.10.12")], 1_100), [Do::Restart { server: 2, version: "0.10.13".into() }]);
    }

    #[test]
    fn a_server_that_put_a_release_in_itself_teaches_the_others_and_leaves_its_old_file() {
        let mut r = Reclaimer::default();
        r.updating(1, Some("0.10.13"), 3_000);
        assert_eq!(r.newest().map(|n| n.version.as_str()), Some("0.10.13"), "learned from the server");
        assert_eq!(r.connected(1, Some("0.10.13"), 3_015), [Do::OffTheOldFile { server: 1, version: "0.10.13".into() }]);
        assert_eq!(r.old_file(1), Some(("0.10.13", 3_015)));
        assert_eq!(r.review(&[server(1, true, "0.10.13"), server(2, true, "0.10.12")], 3_020), [Do::Restart { server: 2, version: "0.10.13".into() }]);
        r.off_the_old_file(1);
        assert_eq!(r.old_file(1), None);
    }

    #[test]
    fn a_failed_own_update_is_kept_for_its_warning_until_it_works() {
        let mut r = Reclaimer::default();
        r.update_failed(1, "The download stopped before it finished.");
        assert_eq!(r.failed(1), Some("The download stopped before it finished"));
        r.self_update(1, true, "automatic updates: checking now and hourly");
        assert_eq!(r.failed(1), None);
        r.self_update(2, false, "auto_update is on, but this build has no release feed");
        assert_eq!(r.failed(2), Some("auto_update is on, but this build has no release feed"));
    }

    #[test]
    fn only_a_release_with_a_server_program_counts() {
        assert!(with_a_program(Some(release("0.10.13"))).is_some());
        let mut notes_only = release("0.10.13");
        notes_only.assets.clear();
        assert!(with_a_program(Some(notes_only)).is_none());
    }
}
