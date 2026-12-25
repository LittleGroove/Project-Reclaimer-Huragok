//! Workshop mod updates the server can't put in (B4, D25; the Python version's `updates/workshop.py`, simulations S1
//! and S1b, run on Project Reclaimer 0.10.8 on 21 November 2026: X9). The server finds, downloads and installs its own
//! mods' new versions; Huragok only restarts.
//!
//! A server installs a downloaded update between games, by itself, except over a mod's map it has open: its game
//! keeps the map open from the first time it plays it, and its console says `[workshop] <item>: installing the update
//! failed (cannot move … aside: Access is denied …); trying again` every 5 s, for good, with players on or not. A
//! restart of its **game** over its console (`restart`, `restart now` with players on) frees it: the program's own
//! supervisor keeps the download and puts it in the moment before the new game opens the map (S1b, 7 of 7). A stop
//! and start doesn't help: a cold start opens the map before the update goes in, and throws the download away.
//!
//! So a held update restarts the server's game, after the game or when it's empty as `restarts.mod_update` says
//! (both after the game by default), its players warned with [`REASON`]. Confirmed by "updated to the version …
//! between games". If two restarts don't put it in, Huragok stops trying and warns (`mod-update-stuck`).
//!
//! **Servers sharing its content folder** (one Project Reclaimer install runs many, D48): none can put it in while any
//! has the map open, and only those that played one of the mod's maps since their game last started have it open. So
//! only those are touched, one at a time as the Python version did (its shutdown pattern, `updates/workshop.py`): each
//! of them but the one holding the download stops after its own game (or at once with nobody on), through the usual
//! restart (D41's checks and save), and is held down by [`DRAIN_JOB`] ([`Do::Drain`]); once they're all down, the one
//! holding it has its game restarted if it uses the mod too (the update goes in as its new game starts, the Python
//! version's "change 1"), or puts it in by itself if it doesn't; once it's in (or stuck), the ones held down start
//! again, already up to date ([`Do::Release`]). Servers that never played the mod are left alone.
//!
//! Pure: the console's lines come in, the restarts to plan and the warnings go out.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

/// Why a server restarts for a held mod update, as its players and its history read it (D25).
pub const REASON: &str = "a mod is updating";
/// Restarts for one update before Huragok only warns.
pub const MOST_RESTARTS: u32 = 2;
/// A failure this long after a restart is the restart not taking (when no new game was seen to start).
pub const FENCE: Duration = Duration::from_secs(20);
/// The job that holds a server stopped for a mod update on its content folder down until the update is in (D48).
pub const DRAIN_JOB: &str = "mod-update-drain";

/// What a server's `[workshop]` line says about an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Its downloaded update can't go in: the map is in use (`cannot move … aside`). The server's own words.
    Held(String),
    /// It's in (`updated to the version … between games`).
    Updated,
    /// Nothing to put in (`the installed copy is the version Steam serves`).
    Current,
    /// Anything else (a download, a lock another server holds this moment, a fault a restart doesn't mend).
    Other,
}

/// What a `[workshop] <item>:` line's words mean.
pub fn read(text: &str) -> Line {
    let lower = text.to_lowercase();
    if lower.starts_with("installing the update failed") {
        // "cannot lock": another server on the folder is installing it this moment; anything but "aside" is another
        // fault (the disk…), which a restart doesn't mend
        if lower.contains("cannot lock") || !lower.contains("aside") {
            return Line::Other;
        }
        let reason = text
            .find('(')
            .and_then(|open| text.rfind(')').filter(|close| *close > open).map(|close| text[open + 1..close].trim().to_string()))
            .unwrap_or_default();
        return Line::Held(reason);
    }
    if lower.starts_with("updated to the version") {
        return Line::Updated;
    }
    if lower.contains("installed copy is the version steam serves") {
        return Line::Current;
    }
    Line::Other
}

/// One server's held update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The items held, by number, with their names.
    pub items: BTreeMap<u64, String>,
    /// The server's own words for why.
    pub reason: String,
    /// Restarts made for it.
    pub restarts: u32,
    /// When the last restart was sent (seconds on the monotonic clock), and whether a new game has started since.
    sent: Option<(Duration, bool)>,
    /// A restart is planned and hasn't been sent yet.
    pub planned: bool,
    /// Two restarts didn't put it in: only warned about now.
    pub stuck: bool,
    /// A person called its restart off: nothing is planned for it until its next game starts.
    pub called_off: bool,
}

impl Held {
    /// Its mods' names, as said: `HugeGrass SPR, Workshop item 3`.
    pub fn names(&self) -> String {
        self.items.values().cloned().collect::<Vec<_>>().join(", ")
    }
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Plan a restart of its game (when the setting says), with [`REASON`].
    Restart {
        /// The server.
        server: i64,
        /// The mods it's for.
        mods: String,
    },
    /// Raise its warning: waiting for that restart (`mod-update-waiting`).
    Waiting {
        /// The server.
        server: i64,
        /// The item.
        item: u64,
        /// The mod.
        name: String,
    },
    /// Two restarts didn't put it in: warn (`mod-update-stuck`), stop trying.
    Stuck {
        /// The server.
        server: i64,
        /// The item.
        item: u64,
        /// The mod.
        name: String,
        /// Restarts made.
        restarts: u32,
        /// Its words.
        reason: String,
    },
    /// Stop it after its game (or at once with nobody on) and hold it down with [`DRAIN_JOB`]: another server on its
    /// content folder holds the update, and this one has the mod's map open too (D48).
    Drain {
        /// The server.
        server: i64,
        /// The mods it's for.
        mods: String,
    },
    /// The update it was held down for is in (or stuck): its [`DRAIN_JOB`] is done, so it starts.
    Release {
        /// The server.
        server: i64,
    },
    /// It's in (or there was nothing to put in): its warnings go, and a restart still planned for it is called off.
    Settled {
        /// The server.
        server: i64,
        /// The item.
        item: u64,
        /// A restart for it was planned and not sent: call it off.
        call_off: bool,
    },
}

/// The servers on one content folder held down while the one holding an update puts it in (D48).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drain {
    /// The server holding the download.
    pub holder: i64,
    /// It has the mod's map open too: its game restarts once the others are down.
    pub holder_uses: bool,
    /// The items it's for.
    pub items: BTreeMap<u64, String>,
    /// The servers stopping (or stopped) for it.
    pub waiting: Vec<i64>,
    /// Those of them that are down.
    pub down: Vec<i64>,
    /// The holder's restart has been asked for.
    pub restarting: bool,
}

/// Every server's held updates.
#[derive(Clone, Debug, Default)]
pub struct Workshop {
    held: HashMap<i64, Held>,
    drains: Vec<Drain>,
}

impl Workshop {
    /// A server's held update, if one.
    pub fn held(&self, server: i64) -> Option<&Held> {
        self.held.get(&server)
    }

    /// The servers held down for an update, each drain with its holder.
    pub fn drains(&self) -> &[Drain] {
        &self.drains
    }

    /// A `[workshop] <item>: <text>` line from `server`, named `name`; `group` is every server sharing its content
    /// folder that's up (itself among them), `users` those of them that may have the item's map open (played one of
    /// its maps since their game last started, or not known); `now` on the monotonic clock.
    #[allow(clippy::too_many_arguments)] // the line's own parts, and who's on its folder
    pub fn line(&mut self, server: i64, item: u64, name: &str, text: &str, group: &[i64], users: &[i64], now: Duration) -> Vec<Do> {
        match read(text) {
            Line::Held(reason) => self.held_up(server, item, name, reason, group, users, now),
            Line::Updated | Line::Current => {
                let mut done = self.release_for(item);
                for member in group.iter().copied().chain(std::iter::once(server)) {
                    if done.iter().any(|d| matches!(d, Do::Settled { server, .. } if *server == member)) {
                        continue;
                    }
                    done.extend(self.settle(member, item));
                }
                done
            }
            Line::Other => Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)] // the line's own parts, and who's on its folder
    fn held_up(&mut self, server: i64, item: u64, name: &str, reason: String, group: &[i64], users: &[i64], now: Duration) -> Vec<Do> {
        let draining = self.drains.iter_mut().find(|drain| drain.holder == server || drain.waiting.contains(&server));
        if let Some(drain) = draining.as_ref()
            && !(drain.holder == server && drain.restarting)
        {
            return Vec::new(); // under way: the drain covers it
        }
        let draining = match draining {
            Some(drain) => {
                drain.items.entry(item).or_insert_with(|| name.to_string());
                true // its own restart was asked for: from here it's tried and warned about as any server's
            }
            None => false,
        };
        let held = self.held.entry(server).or_insert_with(|| Held {
            items: BTreeMap::new(),
            reason: String::new(),
            restarts: 0,
            sent: None,
            planned: false,
            stuck: false,
            called_off: false,
        });
        let new_item = held.items.insert(item, name.to_string()).is_none();
        if !reason.is_empty() {
            held.reason = reason;
        }
        if held.stuck || held.planned || held.called_off {
            return Vec::new(); // said once; a restart already planned covers it; called off for this game
        }
        if let Some((sent, fenced)) = held.sent {
            if !fenced && now.saturating_sub(sent) < FENCE {
                return Vec::new(); // said before the restart took
            }
            if held.restarts >= MOST_RESTARTS {
                held.stuck = true;
                let held = held.clone();
                let mut done: Vec<Do> = held
                    .items
                    .iter()
                    .map(|(item, name)| Do::Stuck { server, item: *item, name: name.clone(), restarts: held.restarts, reason: held.reason.clone() })
                    .collect();
                for item in held.items.keys() {
                    done.extend(self.release_for(*item)); // never left down for an update that won't go in
                }
                return done;
            }
        }
        held.planned = true;
        let mods = held.names();
        let items = held.items.clone();
        let mut done: Vec<Do> = Vec::new();
        if new_item || held.restarts == 0 {
            done.push(Do::Waiting { server, item, name: name.to_string() });
        }
        // Others on its content folder with the mod's map open (D48): held down one by one first; those that never
        // played it are left alone
        let others: Vec<i64> = group.iter().copied().filter(|member| *member != server && users.contains(member)).collect();
        if others.is_empty() || draining {
            done.push(Do::Restart { server, mods });
            return done;
        }
        let holder_uses = users.contains(&server) || !group.contains(&server);
        for member in &others {
            done.push(Do::Drain { server: *member, mods: mods.clone() });
        }
        self.drains.push(Drain { holder: server, holder_uses, items, waiting: others, down: Vec::new(), restarting: false });
        done
    }

    /// A server held for a drain is down (stopped, its [`DRAIN_JOB`] holding it): once they all are, the holder's game
    /// restarts if it uses the mod too (it puts the update in as its new game starts); if it doesn't, it puts it in by
    /// itself now nothing has the map open.
    pub fn down(&mut self, server: i64) -> Vec<Do> {
        let Some(at) = self.drains.iter().position(|drain| drain.waiting.contains(&server)) else { return Vec::new() };
        let drain = &mut self.drains[at];
        if !drain.down.contains(&server) {
            drain.down.push(server);
        }
        if drain.restarting || drain.waiting.iter().any(|member| !drain.down.contains(member)) {
            return Vec::new();
        }
        drain.restarting = true;
        if !drain.holder_uses {
            return Vec::new();
        }
        let mods = drain.items.values().cloned().collect::<Vec<_>>().join(", ");
        vec![Do::Restart { server: drain.holder, mods }]
    }

    /// The servers held down for `item`'s update go (it's in, or stuck): each is released once.
    fn release_for(&mut self, item: u64) -> Vec<Do> {
        let (ending, kept): (Vec<Drain>, Vec<Drain>) = std::mem::take(&mut self.drains).into_iter().partition(|drain| drain.items.contains_key(&item));
        self.drains = kept;
        ending.into_iter().flat_map(|drain| drain.waiting).map(|server| Do::Release { server }).collect()
    }

    /// A drain that can't finish (one of its servers couldn't be stopped for it, or wasn't): every server it holds
    /// goes back up, and the update is tried afresh at its next held line.
    pub fn give_up(&mut self, server: i64) -> Vec<Do> {
        let (ending, kept): (Vec<Drain>, Vec<Drain>) =
            std::mem::take(&mut self.drains).into_iter().partition(|drain| drain.holder == server || drain.waiting.contains(&server));
        self.drains = kept;
        let mut done = Vec::new();
        for drain in ending {
            if let Some(held) = self.held.get_mut(&drain.holder) {
                held.planned = false;
            }
            done.extend(drain.waiting.into_iter().map(|server| Do::Release { server }));
        }
        done
    }

    /// A server stopped or forgotten mid-drain by a person (or gone): never kept waiting on, never released twice.
    pub fn left(&mut self, server: i64) -> Vec<Do> {
        let mut done = Vec::new();
        for drain in &mut self.drains {
            if drain.holder == server {
                // The holder's gone: nothing will put it in now, so the others go back up
                done.extend(drain.waiting.drain(..).map(|server| Do::Release { server }));
            }
        }
        self.drains.retain(|drain| !drain.waiting.is_empty());
        done
    }

    /// Its planned restart was sent (its game restarted over its console) at `now`.
    pub fn restarted(&mut self, server: i64, now: Duration) {
        if let Some(held) = self.held.get_mut(&server) {
            held.planned = false;
            held.restarts += 1;
            held.sent = Some((now, false));
        }
    }

    /// Its planned restart couldn't be planned or sent: tried again at its next failure.
    pub fn not_restarted(&mut self, server: i64) {
        if let Some(held) = self.held.get_mut(&server) {
            held.planned = false;
        }
    }

    /// A new game started on it (its console's `on port …`): a restart sent before it has taken, and one a person
    /// called off is planned again at its next held line.
    pub fn game_started(&mut self, server: i64) {
        if let Some(held) = self.held.get_mut(&server) {
            held.called_off = false;
            if let Some((_, fenced)) = held.sent.as_mut() {
                *fenced = true;
            }
        }
    }

    /// A person called off the restart planned for it (its own held update's, or the one stopping it for a drain): a
    /// drain it's part of can't finish, so every server it held goes back up now; the update isn't planned again
    /// until the game of the server holding it has started afresh (its held line says it every 5 s, and the person
    /// wanted the game played on).
    pub fn called_off(&mut self, server: i64) -> Vec<Do> {
        let mut holders: Vec<i64> =
            self.drains.iter().filter(|drain| drain.holder == server || drain.waiting.contains(&server)).map(|drain| drain.holder).collect();
        if self.held.get(&server).is_some_and(|held| held.planned) {
            holders.push(server);
        }
        let done = self.give_up(server);
        for holder in holders {
            if let Some(held) = self.held.get_mut(&holder) {
                held.planned = false;
                held.called_off = true;
            }
        }
        done
    }

    fn settle(&mut self, server: i64, item: u64) -> Vec<Do> {
        let Some(held) = self.held.get_mut(&server) else {
            return vec![Do::Settled { server, item, call_off: false }];
        };
        held.items.remove(&item);
        let call_off = held.items.is_empty() && held.planned;
        if held.items.is_empty() {
            self.held.remove(&server);
        }
        vec![Do::Settled { server, item, call_off }]
    }

    /// The window's "put it in now", or a person's restart: a stuck one is tried again from the start.
    pub fn try_again(&mut self, server: i64) {
        if let Some(held) = self.held.get_mut(&server) {
            held.called_off = false;
            held.stuck = false;
            held.restarts = 0;
            held.sent = None;
        }
    }

    /// A server is forgotten.
    pub fn forget(&mut self, server: i64) {
        self.held.remove(&server);
        for drain in &mut self.drains {
            drain.waiting.retain(|member| *member != server);
            drain.down.retain(|member| *member != server);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: &str = "installing the update failed (cannot move C:\\S\\content\\Mods\\Workshop\\1111111111 aside: Access is denied. (os error 5)); trying again";

    fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn the_servers_words_are_read_as_it_says_them() {
        assert_eq!(read(HELD), Line::Held("cannot move C:\\S\\content\\Mods\\Workshop\\1111111111 aside: Access is denied. (os error 5)".into()));
        assert_eq!(read("installing the update failed (cannot lock the content folder: another server is installing); trying again"), Line::Other);
        assert_eq!(read("installing the update failed (the disk is full)"), Line::Other, "a restart doesn't mend that");
        assert_eq!(read("updated to the version of 25 Nov 2026 between games"), Line::Updated);
        assert_eq!(read("the installed copy is the version Steam serves"), Line::Current);
        assert_eq!(read("downloading the version of 25 Nov 2026 (installed: 20 Nov 2026)"), Line::Other);
    }

    #[test]
    fn a_held_update_plans_one_restart_said_once_however_often_the_server_repeats_it() {
        let mut w = Workshop::default();
        let first = w.line(1, 1111111111, "HugeGrass SPR", HELD, &[1], &[1], s(0));
        assert_eq!(first, [Do::Waiting { server: 1, item: 1111111111, name: "HugeGrass SPR".into() }, Do::Restart { server: 1, mods: "HugeGrass SPR".into() }]);
        for second in 1..10 {
            assert_eq!(w.line(1, 1111111111, "HugeGrass SPR", HELD, &[1], &[1], s(second * 5)), [], "every 5 s, said once");
        }
        assert!(w.held(1).unwrap().planned);
    }

    #[test]
    fn a_restart_that_puts_it_in_settles_it() {
        let mut w = Workshop::default();
        w.line(1, 7, "Mod", HELD, &[1], &[1], s(0));
        w.restarted(1, s(30));
        assert_eq!(w.line(1, 7, "Mod", "updated to the version of 25 Nov 2026 between games", &[1], &[1], s(35)), [Do::Settled { server: 1, item: 7, call_off: false }]);
        assert_eq!(w.held(1), None);
    }

    #[test]
    fn a_restart_that_doesnt_take_is_tried_once_more_then_only_warned_about() {
        let mut w = Workshop::default();
        w.line(1, 7, "Mod", HELD, &[1], &[1], s(0));
        w.restarted(1, s(30));
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1], &[1], s(35)), [], "said before the restart took");
        w.game_started(1);
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1], &[1], s(40)), [Do::Restart { server: 1, mods: "Mod".into() }], "once more");
        w.restarted(1, s(60));
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1], &[1], s(70)), []);
        let stuck = w.line(1, 7, "Mod", HELD, &[1], &[1], s(81));
        assert_eq!(stuck, [Do::Stuck { server: 1, item: 7, name: "Mod".into(), restarts: 2, reason: "cannot move C:\\S\\content\\Mods\\Workshop\\1111111111 aside: Access is denied. (os error 5)".into() }]);
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1], &[1], s(90)), [], "stuck: said once");
        w.try_again(1);
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1], &[1], s(95)), [Do::Waiting { server: 1, item: 7, name: "Mod".into() }, Do::Restart { server: 1, mods: "Mod".into() }], "asked: tried again, waiting again");
    }

    #[test]
    fn servers_sharing_its_content_folder_and_using_the_mod_are_held_down_one_by_one_then_it_goes_in() {
        // D48, the Python version's shutdown pattern: only those with the map open; each stops after its own game
        let mut w = Workshop::default();
        let done = w.line(1, 7, "Mod", HELD, &[1, 2, 3, 4], &[1, 2, 3], s(0));
        assert_eq!(
            done,
            [
                Do::Waiting { server: 1, item: 7, name: "Mod".into() },
                Do::Drain { server: 2, mods: "Mod".into() },
                Do::Drain { server: 3, mods: "Mod".into() },
            ],
            "server 4 never played it: left alone"
        );
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1, 2, 3, 4], &[1, 2, 3], s(5)), [], "said once");
        assert_eq!(w.down(2), [], "one down, one to go");
        assert_eq!(w.down(3), [Do::Restart { server: 1, mods: "Mod".into() }], "the last one down: the holder's game restarts");
        assert_eq!(w.down(3), [], "once");
        w.restarted(1, s(60));
        let settled = w.line(1, 7, "Mod", "updated to the version of 25 Nov 2026 between games", &[1, 4], &[], s(70));
        assert!(settled.contains(&Do::Release { server: 2 }) && settled.contains(&Do::Release { server: 3 }), "{settled:?}");
        assert!(w.drains().is_empty());
    }

    #[test]
    fn a_holder_that_doesnt_use_the_mod_puts_it_in_by_itself_once_the_users_are_down() {
        let mut w = Workshop::default();
        let done = w.line(1, 7, "Mod", HELD, &[1, 2], &[2], s(0));
        assert_eq!(done, [Do::Waiting { server: 1, item: 7, name: "Mod".into() }, Do::Drain { server: 2, mods: "Mod".into() }]);
        assert_eq!(w.down(2), [], "nothing has the map open now: it goes in by itself");
        let settled = w.line(1, 7, "Mod", "updated to the version of 25 Nov 2026 between games", &[1], &[], s(30));
        assert!(settled.contains(&Do::Release { server: 2 }), "{settled:?}");
    }

    #[test]
    fn a_person_calling_a_drains_restart_off_lets_the_others_back_up_and_waits_for_the_next_game() {
        // A drain whose member's restart is called off would wait for good: the holder's line is the drain's
        let mut w = Workshop::default();
        w.line(1, 7, "Mod", HELD, &[1, 2, 3], &[1, 2, 3], s(0));
        assert_eq!(w.down(2), []);
        assert_eq!(w.called_off(3), [Do::Release { server: 2 }, Do::Release { server: 3 }], "every server it held goes back up");
        assert!(w.drains().is_empty());
        assert_eq!(w.line(1, 7, "Mod", HELD, &[1, 2, 3], &[1, 2, 3], s(5)), [], "not planned again this game");
        w.game_started(1);
        let again = w.line(1, 7, "Mod", HELD, &[1, 2, 3], &[1, 2, 3], s(600));
        assert!(again.contains(&Do::Drain { server: 2, mods: "Mod".into() }), "its next game: tried afresh: {again:?}");
        // One server alone: its own restart called off waits for its next game too
        let mut alone = Workshop::default();
        alone.line(1, 7, "Mod", HELD, &[1], &[1], s(0));
        assert_eq!(alone.called_off(1), []);
        assert_eq!(alone.line(1, 7, "Mod", HELD, &[1], &[1], s(5)), []);
        alone.game_started(1);
        assert!(alone.line(1, 7, "Mod", HELD, &[1], &[1], s(60)).contains(&Do::Restart { server: 1, mods: "Mod".into() }));
        // As the service has it: the holder used the mod too, then its next game hasn't opened the map yet
        let mut two = Workshop::default();
        assert_eq!(two.line(1, 7, "Mod", HELD, &[1, 2], &[1, 2], s(0)), [Do::Waiting { server: 1, item: 7, name: "Mod".into() }, Do::Drain { server: 2, mods: "Mod".into() }]);
        assert_eq!(two.called_off(2), [Do::Release { server: 2 }]);
        assert_eq!(two.line(1, 7, "Mod", HELD, &[1, 2], &[1, 2], s(5)), []);
        two.game_started(1);
        assert_eq!(two.line(1, 7, "Mod", HELD, &[1, 2], &[2], s(10)), [Do::Waiting { server: 1, item: 7, name: "Mod".into() }, Do::Drain { server: 2, mods: "Mod".into() }]);
        // A call-off of something else (no held update there) changes nothing
        assert_eq!(Workshop::default().called_off(9), []);
    }

    #[test]
    fn a_drain_whose_holder_goes_lets_the_others_back_up_and_a_stuck_one_too() {
        let mut w = Workshop::default();
        w.line(1, 7, "Mod", HELD, &[1, 2], &[1, 2], s(0));
        assert_eq!(w.left(1), [Do::Release { server: 2 }], "nothing will put it in now");
        let mut stuck = Workshop::default();
        stuck.line(1, 7, "Mod", HELD, &[1, 2], &[1, 2], s(0));
        stuck.down(2);
        for sent in [20, 50] {
            stuck.restarted(1, s(sent));
            stuck.game_started(1);
        }
        let done = stuck.line(1, 7, "Mod", HELD, &[1], &[1], s(90));
        assert!(done.iter().any(|d| matches!(d, Do::Stuck { .. })) && done.contains(&Do::Release { server: 2 }), "never left down: {done:?}");
    }
}
