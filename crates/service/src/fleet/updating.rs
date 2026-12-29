//! The fleet's side of the updates (`crate::updates`, the decisions `crates/updates`'s): Huragok's own new versions
//! looked for, said and installed; Project Reclaimer's releases and held mod updates restarting servers, each with its
//! reason for players and its own setting; their warnings.

use std::time::{Duration, Instant};

use serde_json::json;
use superintendent::{Level, Phase, Request, Restart, When};
use updates::{notes, own, reclaimer, version, workshop};

use super::{Fleet, VERSION};
use crate::ipc::{self, Reply};
use crate::say::from;
use crate::unit::{Ctx, ForUpdates, Msg};
use crate::updates::{self as run, Came, Handover, Setup, Waiting};

/// The servers are looked at against the newest release this often (no network).
const REVIEW_EVERY: Duration = Duration::from_secs(60);

fn when_for(own: Option<When>, huragoks: When) -> When {
    own.unwrap_or(huragoks)
}

/// When, in a sentence: "it stops after its game" (not [`When::words`]' "after game", a label).
fn when_said(when: When) -> &'static str {
    match when {
        When::Now => "now",
        When::AfterGame => "after its game",
        When::WhenEmpty => "once nobody is on",
    }
}

impl Fleet {
    /// Where updates come from, and what an update replaces: GitHub (a fake one in tests). Before [`Fleet::boot`].
    /// Without it nothing asks GitHub.
    pub fn updates_with(&mut self, setup: Setup) {
        // The program as it is now, the one this Huragok runs: one replaced since is never installed over (F10)
        self.updates.program_seen = setup.program.as_deref().and_then(run::Seen::of);
        self.updates.setup = Some(setup);
    }

    /// The new version, put in: Huragok has closed for it, and the service starts it ([`run::hand_over`]).
    pub fn take_handover(&mut self) -> Option<Handover> {
        self.updates.handover.take()
    }

    /// Why installs are held back now (the takeover from Python), if they are.
    fn held(&self) -> Option<String> {
        notes::held(self.store.conn())
    }

    /// For `status` and the window.
    pub(super) fn update_view(&self) -> ipc::UpdateView {
        self.updates.view(self.settings.updates_beta, self.settings.updates_auto, self.held())
    }

    fn say_updates(&mut self, level: Level, server: Option<(i64, &str)>, kind: &str, text: &str) {
        self.say(from::UPDATES, level, server, kind, text);
    }

    fn huragok_news(&mut self, name: &str, data: serde_json::Value) {
        self.discord_do(|bot, cx| bot.happened(cx, discord::Happened::Huragok { name: name.to_string(), data }));
    }

    /// As Huragok starts: what the update before it left (a version put back, one just installed, one that failed),
    /// said; the first looks planned.
    pub(super) fn updates_boot(&mut self) {
        if let Some(back) = notes::take(self.store.conn(), notes::PUT_BACK) {
            let text = format!(
                "Huragok {} didn't come up ({}), so {} was put back and started again. {} isn't tried again by itself: \
                 Install on the Huragok page, or `huragok update`, tries it again",
                back.version, back.why, back.other, back.version
            );
            self.say_updates(Level::Error, None, "update.put_back", &text);
            self.huragok_news("update.put_back", json!({"version": back.version, "back": back.other, "why": back.why}));
        }
        if let Some(installed) = notes::take(self.store.conn(), notes::INSTALLED)
            && version::same(&installed.version, VERSION)
        {
            let text = format!(
                "Huragok updated from {} to {VERSION}; {} is kept beside it until this version has proven itself",
                installed.other, installed.other
            );
            self.say_updates(Level::Info, None, "update.installed", &text);
            self.icons_refreshed();
        }
        match notes::read(self.store.conn(), notes::FAILED) {
            Some(failed) if version::same(&failed.version, VERSION) => {
                let _ = notes::clear(self.store.conn(), notes::FAILED); // that version runs now
            }
            Some(failed) => self.updates.own.failed = Some((failed.version, failed.why)),
            None => {}
        }
        if let Some(setup) = &self.updates.setup {
            let now = Instant::now();
            self.updates.next_own = Some(now + setup.first_look.unwrap_or(own::FIRST_LOOK));
            self.updates.next_reclaimer = Some(now + setup.first_look.unwrap_or(reclaimer::FIRST_LOOK));
        }
    }

    /// Just updated: the install's icon files written from this version's own mark (the Mac's app icon, Linux's desktop
    /// icons; decided 2026-12-03), so a change to the mark needs no reinstall; said when any was.
    fn icons_refreshed(&mut self) {
        let Some(icons) = self.updates.setup.as_ref().and_then(|setup| setup.icons.clone()) else { return };
        match icons() {
            Ok(written) if written.is_empty() => {}
            Ok(written) => {
                let files: Vec<String> = written.iter().map(|file| file.display().to_string()).collect();
                let text = format!("Its icon and entries are this version's own now: {}", files.join(", "));
                self.say_updates(Level::Info, None, "update.icons", &text);
            }
            Err(why) => {
                let text = format!("Its icon couldn't be written for this version ({why}): the last version's shows until it can");
                self.say_updates(Level::Warning, None, "update.icons", &text);
            }
        }
    }

    /// Each tick: what came back from GitHub, what the servers said, the looks that are due, the servers against the
    /// newest release, and an automatic install at a quiet moment.
    pub(super) fn updates_tick(&mut self) {
        for came in self.updates.came() {
            self.updates_came(came);
        }
        let heard: Vec<(i64, ForUpdates)> =
            self.units.iter_mut().flat_map(|unit| unit.take_for_updates().into_iter().map(|said| (unit.id, said)).collect::<Vec<_>>()).collect();
        for (id, said) in heard {
            self.updates_heard(id, said);
        }
        let now = Instant::now();
        if let Some(setup) = self.updates.setup.clone() {
            if !self.updates.looking_own && self.updates.next_own.is_some_and(|due| due <= now) {
                self.updates.looking_own = true;
                self.updates.next_own = Some(now + own::LOOK_EVERY);
                run::look_own(&self.rt, &setup, VERSION, self.settings.updates_beta, self.updates.tx.clone(), None, false);
            }
            if !self.updates.looking_reclaimer && self.updates.next_reclaimer.is_some_and(|due| due <= now) {
                self.updates.looking_reclaimer = true;
                self.updates.next_reclaimer = Some(now + reclaimer::LOOK_EVERY);
                run::look_reclaimer(&self.rt, &setup, VERSION, self.updates.tx.clone());
            }
        }
        if now >= self.updates.next_review {
            self.updates.next_review = now + REVIEW_EVERY;
            self.review_releases();
        }
        self.drains_tick();
        self.install_when_quiet();
    }

    /// No server in the middle of a countdown, a stop or a start: an update now cuts nothing short.
    fn quiet(&self) -> Option<String> {
        self.units.iter().find(|unit| unit.manager.phase().is_busy()).map(|unit| unit.found.name.clone())
    }

    /// `updates.auto`'s install, once nothing is mid-way (at most [`own::QUIET_WAIT`]: the servers keep running either
    /// way).
    fn install_when_quiet(&mut self) {
        let Some(waiting) = self.updates.waiting.as_ref() else { return };
        if self.updates.own.installing {
            self.updates.waiting = None;
            return;
        }
        if let Some(why) = self.held() {
            if !waiting.said {
                self.say_updates(Level::Info, None, "update.held", &format!("Huragok's update waits: {why}"));
                if let Some(waiting) = self.updates.waiting.as_mut() {
                    waiting.said = true;
                }
            }
            return;
        }
        let waited = waiting.since.elapsed();
        if let Some(busy) = self.quiet()
            && waited < own::QUIET_WAIT
        {
            if !waiting.said {
                let text = format!("Huragok's update waits for a quiet moment: {busy} is in the middle of a restart, a stop or a start");
                self.say_updates(Level::Info, None, "update.waiting", &text);
                if let Some(waiting) = self.updates.waiting.as_mut() {
                    waiting.said = true;
                }
            }
            return;
        }
        self.updates.waiting = None;
        self.begin_download(None, "updates.auto is on");
    }

    /// The pending release's file downloaded and checked, off the loop.
    fn begin_download(&mut self, asked: Option<tokio::sync::oneshot::Sender<Reply>>, why: &str) {
        let (Some(release), Some(Ok(asset))) = (self.updates.own.pending.clone(), self.updates.own.asset.clone()) else {
            if let Some(asked) = asked {
                let _ = asked.send(Reply::no("There's no new version with a build for this computer to install."));
            }
            return;
        };
        self.updates.own.installing = true;
        let text = format!("Updating to Huragok {} ({why}): downloading it. The servers keep running", release.version);
        self.say_updates(Level::Warning, None, "update.installing", &text);
        run::download(&self.rt, VERSION, &release, &asset, self.updates.tx.clone(), asked);
    }

    /// `huragok update` and the window's buttons (`whence`: "over the local connection"), and a server card's Check
    /// for updates in Discord: look now (and say what's found), or install.
    pub(super) fn updates_ask(&mut self, install: bool, reply: tokio::sync::oneshot::Sender<Reply>, whence: &str) {
        let words = if install { "install Huragok's new version" } else { "look for a new version of Huragok" };
        self.say(from::SERVICE, Level::Info, None, "request", &format!("{words} {whence}"));
        let Some(setup) = self.updates.setup.clone() else {
            let _ = reply.send(Reply::no("This Huragok doesn't look for updates (it wasn't told where GitHub is)."));
            return;
        };
        if install {
            if let Some(why) = self.held() {
                let _ = reply.send(Reply::no(format!("Nothing is installed while {why}.")));
                return;
            }
            if !self.updates.can_install() {
                let _ = reply.send(Reply::no(
                    "This copy isn't installed or portable (it runs from where it was built or downloaded), so it can't update \
                     itself: install it (`huragok install`), or download the new version.",
                ));
                return;
            }
            if self.updates.own.installing {
                let version = self.updates.own.pending.as_ref().map(|r| r.version.clone()).unwrap_or_default();
                let _ = reply.send(Reply::yes(format!("Already installing Huragok {version}.")));
                return;
            }
            self.updates.own.installing = true; // no install of its own meanwhile
        }
        // Asked again now: what was found an hour ago may be pulled or overtaken since
        run::look_own(&self.rt, &setup, VERSION, self.settings.updates_beta, self.updates.tx.clone(), Some(reply), install);
    }

    /// A server card's Check for updates (Discord, staff): Huragok's own looked for now, as `huragok update --check`
    /// does; what came back goes to the card as [`Msg::UpdatesChecked`], however long GitHub takes.
    pub(super) fn check_updates_for_discord(&mut self, ask: u64) {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.updates_ask(false, reply, "from Discord (a server card's Check for updates)");
        let fleet = self.tx.clone();
        self.rt.spawn(async move {
            let reply = answer.await.unwrap_or_else(|_| Reply::no("Huragok closed before GitHub answered."));
            let _ = fleet.send(Msg::UpdatesChecked { ask, reply: Box::new(reply) });
        });
    }

    /// What a card's Check for updates says: Huragok's own look, then Project Reclaimer's newest release as the last
    /// look found it (every 15 minutes), with the servers behind it.
    pub(super) fn updates_checked_text(&self, reply: &Reply) -> String {
        let mut lines = vec![format!("**Huragok:** {}", reply.message.trim())];
        match self.updates.reclaimer.newest() {
            Some(newest) => {
                let behind: Vec<String> = self
                    .units
                    .iter()
                    .filter_map(|unit| unit.version.as_deref().filter(|v| version::newer(&newest.version, v)).map(|v| format!("{} ({v})", unit.found.name)))
                    .collect();
                let servers = if behind.is_empty() { "every server that said its version runs it".to_string() } else { format!("behind it: {}", behind.join(", ")) };
                lines.push(format!("**Project Reclaimer:** {} is the newest release; {servers}.", newest.version));
            }
            None if self.updates.setup.is_none() => {}
            None => lines.push("**Project Reclaimer:** its releases haven't been looked at yet (every 15 minutes).".into()),
        }
        lines.join("\n")
    }

    fn updates_came(&mut self, came: Came) {
        match came {
            Came::Own { found, asked, install } => self.own_looked(found, asked, install),
            Came::Reclaimer(found) => self.reclaimer_looked(found),
            Came::Program { version, result, asked } => self.program_came(&version, result, asked),
        }
    }

    fn own_looked(&mut self, found: Result<Option<updates::Release>, String>, asked: Option<tokio::sync::oneshot::Sender<Reply>>, install: bool) {
        if asked.is_none() {
            self.updates.looking_own = false;
        }
        if install {
            self.updates.own.installing = false; // looked: the install itself sets it again
        }
        let pending_before = self.updates.own.pending.clone();
        let quiet = asked.is_none();
        let now = self.now().wall.as_second();
        let auto = self.settings.updates_auto && !install;
        let looked = self.updates.own.looked(found, auto, quiet || install, now);
        if let Some(why) = &looked.error {
            let level = if quiet { Level::Info } else { Level::Warning };
            self.say_updates(level, None, "update.look", &format!("Couldn't look for a new Huragok: {why}"));
            if install && pending_before.is_some() {
                // GitHub not answering: what was found before
                self.updates.own.pending = pending_before;
            } else if let Some(asked) = asked {
                let _ = asked.send(Reply::no(format!("Couldn't ask GitHub whether there's a newer Huragok: {why}")));
                return;
            }
        }
        if looked.announce {
            let lines = self.updates.own.announcement(self.settings.updates_auto, self.updates.can_install());
            for line in &lines {
                self.say_updates(Level::Warning, None, "update.available", line);
            }
            if let Some(release) = self.updates.own.pending.clone() {
                let data = json!({"version": release.version, "beta": release.beta, "page": release.page, "auto": self.settings.updates_auto && self.updates.can_install()});
                self.huragok_news("update.available", data);
            }
        }
        if looked.install && self.updates.can_install() && self.updates.waiting.is_none() {
            self.updates.waiting = Some(Waiting { since: Instant::now(), said: false });
        }
        let Some(asked) = asked else { return };
        let Some(release) = self.updates.own.pending.clone() else {
            let _ = asked.send(Reply::yes(format!("Huragok {VERSION} is the newest version.")));
            return;
        };
        if !install {
            let lines = self.updates.own.announcement(self.settings.updates_auto, self.updates.can_install());
            let _ = asked.send(Reply::yes(lines.join("\n")));
            return;
        }
        if let Some(Err(why)) = &self.updates.own.asset {
            let _ = asked.send(Reply::no(format!("{why}.")));
            return;
        }
        let why = if self.updates.own.failed_before(&release.version) { "asked again" } else { "asked" };
        self.begin_download(Some(asked), why);
    }

    fn program_came(&mut self, version: &str, result: Result<updates::unpack::Unpacked, String>, asked: Option<tokio::sync::oneshot::Sender<Reply>>) {
        let program = self.updates.setup.as_ref().and_then(|setup| setup.program.clone());
        let put = match (result, &program) {
            (Ok(unpacked), Some(program)) => match self.held() {
                Some(why) => Err(format!("nothing is installed while {why}")),
                None => run::put_in(program, &unpacked, self.updates.program_seen.as_ref()),
            },
            (Ok(_), None) => Err("this copy can't update itself".to_string()),
            (Err(why), _) => Err(why),
        };
        let now = self.now().wall.as_second();
        let put = match put {
            Ok(warning) => {
                if let Some(warning) = warning {
                    self.say_updates(Level::Warning, None, "update.installed", &format!("Huragok {version}: {warning}"));
                }
                Ok(())
            }
            Err(why) => Err(why),
        };
        if let Err(why) = put {
            self.updates.own.failed(version, &why);
            let note = notes::Note { version: version.to_string(), other: VERSION.to_string(), why: why.clone(), at: now };
            let _ = notes::write(self.store.conn(), notes::FAILED, &note);
            self.say_updates(Level::Error, None, "update.failed", &format!("Update failed, still on {VERSION}: {why}"));
            if self.settings.updates_auto {
                let text = format!(
                    "Huragok doesn't try {version} again by itself; it tries a newer release when one is out. To try {version} \
                     again: Install on the Huragok page, or `huragok update`"
                );
                self.say_updates(Level::Warning, None, "update.failed", &text);
            }
            self.huragok_news("update.failed", json!({"version": version, "why": why}));
            if let Some(asked) = asked {
                let _ = asked.send(Reply::no(format!("Update failed, still on {VERSION}: {why}")));
            }
            return;
        }
        let (Some(program), Some(setup)) = (program, self.updates.setup.clone()) else { return };
        let note = notes::Note { version: version.to_string(), other: VERSION.to_string(), why: String::new(), at: now };
        let _ = notes::write(self.store.conn(), notes::INSTALLED, &note);
        let _ = notes::clear(self.store.conn(), notes::FAILED);
        // Installed afresh, it proves itself afresh: a proof from an install of it before (gone back from since) would
        // end the watch at once, and a start that now fails would never be put back (audit 2026-12-07, F12)
        self.store.unproven(version);
        let text = format!(
            "Installed Huragok {version} ({VERSION} kept beside it); starting it. The servers keep running, and it's put back \
             if it doesn't come up within 2 minutes"
        );
        self.say_updates(Level::Warning, None, "update.installed", &text);
        self.updates.handover = Some(Handover { program, version: version.to_string(), replaced: VERSION.to_string(), start: setup.start });
        if let Some(asked) = asked {
            let _ = asked.send(Reply::yes(format!("Installed Huragok {version}: Huragok starts again on it now, and the servers keep running.")));
        }
        let _ = self.tx.send(Msg::Close { reply: None }); // closed as at a stop of the system's, never the host's
    }

    // ---- Project Reclaimer's releases ------------------------------------------------------------------------------

    fn reclaimer_looked(&mut self, found: Result<Option<updates::Release>, String>) {
        self.updates.looking_reclaimer = false;
        let release = match found {
            Ok(Some(release)) => release,
            Ok(None) => return,
            Err(why) => {
                self.say_updates(Level::Debug, None, "release.look", &format!("Couldn't look for Project Reclaimer's releases: {why}"));
                return;
            }
        };
        let now = self.now().wall.as_second();
        let (said, done) = self.updates.reclaimer.release(&release, now);
        for said in said {
            if let reclaimer::Said::Pulled { pulled, newest } = said {
                let text = format!(
                    "Project Reclaimer {pulled} is no longer GitHub's newest release ({newest} is, again): it was pulled, so no \
                     server restarts for it"
                );
                self.say_updates(Level::Warning, None, "release.pulled", &text);
            }
        }
        self.release_dos(done);
        self.updates.next_review = Instant::now(); // the servers against it now
    }

    /// Every server against the newest release: restarts planned, warnings brought up to date.
    fn review_releases(&mut self) {
        let now = self.now().wall.as_second();
        let servers: Vec<reclaimer::Server> = self
            .units
            .iter()
            .map(|unit| reclaimer::Server {
                id: unit.id,
                auto_update: unit.found.auto_update,
                version: unit.version.clone(),
                up: unit.manager.phase() == Phase::Running,
            })
            .collect();
        let done = self.updates.reclaimer.review(&servers, now);
        if let Some(reclaimer::Said::Out { version }) = self.updates.reclaimer.announce() {
            let behind: Vec<String> = self.units.iter().filter(|u| u.version.as_deref().is_some_and(|v| version::newer(&version, v))).map(|u| u.found.name.clone()).collect();
            if !behind.is_empty() {
                let text = format!("Project Reclaimer {version} is out (behind it: {})", behind.join(", "));
                self.say_updates(Level::Info, None, "release.out", &text);
            }
        }
        self.release_dos(done);
        self.release_warnings(now);
    }

    fn release_dos(&mut self, done: Vec<reclaimer::Do>) {
        for what in done {
            match what {
                reclaimer::Do::Restart { server, version } => {
                    if !self.plan_release_restart(server, &version, false) {
                        self.updates.reclaimer.not_planned(server);
                    }
                }
                reclaimer::Do::CallOff { server } => {
                    if let Some(index) = self.units.iter().position(|u| u.id == server) {
                        let now = self.now();
                        let mut ctx = ctx!(self, now);
                        let answer = self.units[index].ask(Request::CallOff { reason: reclaimer::REASON.into() }, &mut ctx);
                        if answer.ok {
                            let name = self.units[index].found.name.clone();
                            self.say_updates(Level::Info, Some((server, &name)), "release.call_off", "its restart for a Project Reclaimer release isn't needed any more: called off");
                        }
                    }
                }
                reclaimer::Do::OffTheOldFile { server, version } => {
                    self.plan_release_restart(server, &version, true);
                }
            }
        }
    }

    /// A release's restart planned on a server, when its setting says, its players told why; with `old_file`, the old
    /// program file removed while it's stopped. Whether it was planned.
    fn plan_release_restart(&mut self, server: i64, version: &str, old_file: bool) -> bool {
        let Some(index) = self.units.iter().position(|u| u.id == server) else { return false };
        let when = when_for(self.units[index].own.reclaimer_update, self.settings.reclaimer_update);
        let tell = lore::callout("release out", &format!("This server restarts after this game: {} (Project Reclaimer {version}). Update your game to rejoin.", reclaimer::REASON));
        let name = self.units[index].found.name.clone();
        let now = self.now();
        let mut ctx = ctx!(self, now);
        if old_file {
            let job = Request::AddJob { key: reclaimer::OLD_FILE_JOB.into(), label: "removing the program file from before its update".into() };
            self.units[index].ask(job, &mut ctx);
        }
        let restart = Restart { when, reason: reclaimer::REASON.into(), manual: false, by: ctx.settings.name.clone(), tell, ..Restart::default() };
        let answer = self.units[index].ask(Request::Restart(restart), &mut ctx);
        let text = if old_file {
            format!("it updated itself to Project Reclaimer {version}, but its program still runs from the old file: {} ({})", answer.message, when.words())
        } else {
            format!("Project Reclaimer {version} is out: {} ({}), so it installs it as it starts", answer.message, when.words())
        };
        let level = if answer.ok { Level::Info } else { Level::Debug };
        self.say_updates(level, Some((server, &name)), "release.restart", &text);
        if answer.ok {
            self.vergil_do(|vergil, cx| vergil.rules_update_waiting(cx, server)); // the event rules' `update_waiting`
        }
        answer.ok
    }

    /// The release warnings (`release-pinned`, `release-overdue`, `release-old-file`) for every server.
    fn release_warnings(&mut self, now: i64) {
        let zone = self.now().zone.clone();
        let clock = |at: i64| {
            let Ok(at) = superintendent::jiff::Timestamp::from_second(at) else { return String::new() };
            zone.to_datetime(at).strftime("%d %b %H:%M").to_string()
        };
        let newest = self.updates.reclaimer.newest().cloned();
        for index in 0..self.units.len() {
            let unit = &self.units[index];
            let id = unit.id;
            let out_said = newest.as_ref().map(|n| clock(n.out)).unwrap_or_default();
            let old = self.updates.reclaimer.old_file(id).map(|(v, since)| (v.to_string(), since, clock(since)));
            let old_name = unit.found.program.as_ref().and_then(|p| p.file_name()).map(|n| format!("{}.old", n.to_string_lossy())).unwrap_or_default();
            let version = unit.version.clone().unwrap_or_default();
            let config = unit.found.config_path();
            let failed = self.updates.reclaimer.failed(id).map(str::to_string);
            let look = warnings::checks::Releases {
                version: &version,
                newest: newest.as_ref().map(|n| (n.version.as_str(), n.out, out_said.as_str(), n.page.as_str())),
                auto_update: unit.found.auto_update,
                up: unit.manager.phase() == Phase::Running,
                behind_since: self.updates.reclaimer.behind_since(id).unwrap_or(now),
                failed: failed.as_deref(),
                old_file: old.as_ref().map(|(v, since, said)| (v.as_str(), *since, said.as_str(), old_name.as_str())),
                config: &config,
                now,
            };
            let found = warnings::checks::releases(&look);
            let now = self.now();
            let mut ctx = ctx!(self, now);
            self.units[index].warn(&mut ctx, "releases", found);
        }
    }

    // ---- what the servers said ---------------------------------------------------------------------------------------

    fn updates_heard(&mut self, id: i64, said: ForUpdates) {
        let now = self.now();
        let wall = now.wall.as_second();
        match said {
            ForUpdates::Started => {
                self.updates.reclaimer.started(id);
                self.updates.reclaimer.off_the_old_file(id); // its program starts from its file afresh
            }
            ForUpdates::Version(version) => {
                let done = self.updates.reclaimer.connected(id, Some(&version), wall);
                self.release_dos(done);
            }
            ForUpdates::Updating(version) => self.updates.reclaimer.updating(id, version.as_deref(), wall),
            ForUpdates::Downloading(version) => self.downloading(id, &version),
            ForUpdates::SelfUpdate(text) => {
                let lower = text.to_lowercase();
                let on = lower.starts_with("automatic updates enabled") || lower.starts_with("automatic updates: checking");
                self.updates.reclaimer.self_update(id, on, &text);
            }
            ForUpdates::UpdateFailed(reason) => {
                self.updates.reclaimer.update_failed(id, &reason);
                self.updates.next_review = Instant::now();
            }
            ForUpdates::GameStarted => self.updates.workshop.game_started(id),
            ForUpdates::GameRestarted(reason) => {
                if reason == workshop::REASON {
                    let mono = Duration::from_millis(u64::try_from(now.mono.as_millis()).unwrap_or(0));
                    self.updates.workshop.restarted(id, mono);
                }
            }
            ForUpdates::Workshop { item, text } => self.workshop_line(id, item, &text),
            // Its restart for an update didn't happen (its link dropped, or `dedicated check` refused it, D41): planned
            // again at the next look while it's still behind, or at the next time its update is held
            ForUpdates::NotRestarted(reason) => {
                if reason == reclaimer::REASON {
                    self.updates.reclaimer.not_planned(id);
                } else if reason == workshop::REASON {
                    self.updates.workshop.not_restarted(id);
                    // A drain can't finish without it: the others go back up (tried afresh at the next held line)
                    let done = self.updates.workshop.give_up(id);
                    self.workshop_dos(done);
                }
            }
            // A person called its mod update's restart off (the window, Discord's Call off, `!restartserver off`): a
            // drain it was part of can't finish, so the others go back up now, and the update waits for its next game
            // (a Project Reclaimer release's stays called off until it restarts some other way, as before)
            ForUpdates::CalledOff(reason) => {
                if reason == workshop::REASON {
                    let done = self.updates.workshop.called_off(id);
                    self.workshop_dos(done);
                }
            }
        }
    }

    /// `[update] downloading Project Reclaimer X`: its own updater stops its game a few seconds later, at once and
    /// mid-game (S2d); its players are told now, so they don't think it crashed. Nothing is restarted for it.
    fn downloading(&mut self, id: i64, version: &str) {
        let Some(index) = self.units.iter().position(|u| u.id == id) else { return };
        let version = version.trim_start_matches('v');
        let line = lore::callout(
            "self update",
            &format!("This server is updating to Project Reclaimer {version} and restarts in a few seconds. Update your game to rejoin."),
        );
        let name = self.units[index].found.name.clone();
        let now = self.now();
        let mut ctx = ctx!(self, now);
        let answer = match line {
            Some(text) => self.units[index].ask(Request::Say { text }, &mut ctx),
            None => superintendent::Answer::no("no words for it"),
        };
        let text = format!("downloading Project Reclaimer {version} itself (auto_update): it restarts on it in a few seconds ({})", answer.message);
        self.say_updates(Level::Info, Some((id, &name)), "release.downloading", &text);
    }

    /// A `[workshop]` line: a held update restarts the game (of every server on its content folder), when the setting
    /// says, its players told why.
    fn workshop_line(&mut self, id: i64, item: u64, text: &str) {
        let Some(index) = self.units.iter().position(|u| u.id == id) else { return };
        let content = self.units[index].found.content.clone();
        let group: Vec<i64> = self
            .units
            .iter()
            .filter(|u| crate::places::same_place(&u.found.content, &content) && matches!(u.manager.phase(), Phase::Running | Phase::External))
            .map(|u| u.id)
            .collect();
        let name = mod_name(&content, item);
        // Those that may have its map open (D48): they played one of its maps since their game last started
        let maps = mod_maps(&content, item);
        let users: Vec<i64> = self.units.iter().filter(|u| group.contains(&u.id) && u.may_have_open(&maps, item)).map(|u| u.id).collect();
        let now = self.now();
        let mono = Duration::from_millis(u64::try_from(now.mono.as_millis()).unwrap_or(0));
        let done = self.updates.workshop.line(id, item, &name, text, &group, &users, mono);
        self.workshop_dos(done);
    }

    /// Each tick, the drains under way (D48): a server held for one that's down is said so (the last one down sets the
    /// holder's restart off); a holder that has gone lets the others back up.
    pub(super) fn drains_tick(&mut self) {
        let drains = self.updates.workshop.drains().to_vec();
        let mut done = Vec::new();
        for drain in drains {
            let up = |id: i64| self.units.iter().find(|u| u.id == id).is_some_and(|u| matches!(u.manager.phase(), Phase::Running | Phase::External | Phase::Countdown | Phase::Stopping));
            if !up(drain.holder) && !drain.restarting {
                done.extend(self.updates.workshop.left(drain.holder));
                continue;
            }
            for member in drain.waiting.iter().filter(|m| !drain.down.contains(m)) {
                let down = self.units.iter().find(|u| u.id == *member).is_none_or(|u| u.draining() || u.manager.phase().is_down());
                if down {
                    done.extend(self.updates.workshop.down(*member));
                }
            }
        }
        self.workshop_dos(done);
    }

    fn workshop_dos(&mut self, done: Vec<workshop::Do>) {
        for what in done {
            match what {
                workshop::Do::Waiting { server, item, name } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let when = when_for(self.units[index].own.mod_update, self.settings.mod_update);
                    let when = if when == When::WhenEmpty { "once nobody is on" } else { "now its game has ended" };
                    let finding = warnings::Finding::new("mod-update-waiting").key(item.to_string()).field("mod", name).field("when", when);
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    self.units[index].warn_one(&mut ctx, "workshop", finding);
                }
                workshop::Do::Restart { server, mods } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let when = when_for(self.units[index].own.mod_update, self.settings.mod_update);
                    let name = self.units[index].found.name.clone();
                    let tell = lore::callout("mod update", &format!("This server's game restarts after this game: {} ({mods}).", workshop::REASON));
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    // Its game alone, over its console: one started elsewhere through its own console too (`console`)
                    let restart = Restart { when, reason: workshop::REASON.into(), manual: false, by: ctx.settings.name.clone(), tell, game: true, console: true, ..Restart::default() };
                    let answer = self.units[index].ask(Request::Restart(restart), &mut ctx);
                    if !answer.ok {
                        self.updates.workshop.not_restarted(server);
                    } else {
                        self.vergil_do(|vergil, cx| vergil.rules_update_waiting(cx, server)); // the event rules' `update_waiting`
                    }
                    let text = format!(
                        "the new version of {mods} was downloaded but can't go in while its map is in use: its game restarts {} ({})",
                        when_said(when),
                        answer.message
                    );
                    self.say_updates(if answer.ok { Level::Info } else { Level::Warning }, Some((server, &name)), "mod.restart", &text);
                }
                workshop::Do::Stuck { server, item, name, restarts, reason } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let finding = warnings::Finding::new("mod-update-stuck")
                        .key(item.to_string())
                        .field("mod", name)
                        .field("restarts", restarts.to_string())
                        .field("reason", if reason.is_empty() { "the map is in use".to_string() } else { reason });
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    self.units[index].unwarn(&mut ctx, &["mod-update-waiting"], Some(&item.to_string()));
                    self.units[index].warn_one(&mut ctx, "workshop", finding);
                }
                workshop::Do::Drain { server, mods } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let name = self.units[index].found.name.clone();
                    if self.units[index].manager.phase() == Phase::External {
                        // Not started from here: never stopped, so its game restarts over its own console instead
                        self.workshop_dos(vec![workshop::Do::Restart { server, mods }]);
                        continue;
                    }
                    let when = when_for(self.units[index].own.mod_update, self.settings.mod_update);
                    let tell = lore::callout(
                        "mod update",
                        &format!("This server stops after this game while {mods} updates on the servers sharing its mods, and is back in a few minutes."),
                    );
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    let label = format!("waiting while {mods} goes in on the servers sharing its content folder");
                    self.units[index].ask(Request::AddJob { key: workshop::DRAIN_JOB.into(), label }, &mut ctx);
                    // Through the usual restart (D41: checked and saved first), held down by its job until it's in
                    let restart = Restart { when, reason: workshop::REASON.into(), manual: false, by: ctx.settings.name.clone(), tell, ..Restart::default() };
                    let answer = self.units[index].ask(Request::Restart(restart), &mut ctx);
                    let text = format!(
                        "it has {mods}'s map open too, so it stops {} while the new version goes in on its content folder, one server at a time ({})",
                        when_said(when),
                        answer.message
                    );
                    self.say_updates(if answer.ok { Level::Info } else { Level::Warning }, Some((server, &name)), "mod.drain", &text);
                    if !answer.ok {
                        let now = self.now();
                        let mut ctx = ctx!(self, now);
                        self.units[index].ask(Request::DropJob { key: workshop::DRAIN_JOB.into() }, &mut ctx);
                        let next = self.updates.workshop.down(server); // nothing more to wait for from it
                        self.workshop_dos(next);
                    }
                }
                workshop::Do::Release { server } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let name = self.units[index].found.name.clone();
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    let text = if self.units[index].release(&mut ctx) {
                        "the mod update it stopped for is in (or won't go in now): it starts again"
                    } else {
                        "it doesn't stop for the mod update after all: it carries on"
                    };
                    self.say_updates(Level::Info, Some((server, &name)), "mod.released", text);
                }
                workshop::Do::Settled { server, item, call_off } => {
                    let Some(index) = self.units.iter().position(|u| u.id == server) else { continue };
                    let now = self.now();
                    let mut ctx = ctx!(self, now);
                    self.units[index].unwarn(&mut ctx, &["mod-update-waiting", "mod-update-stuck"], Some(&item.to_string()));
                    if call_off {
                        self.units[index].ask(Request::CallOff { reason: workshop::REASON.into() }, &mut ctx);
                    }
                }
            }
        }
    }
}

/// The names a Workshop item's maps go by, lower case: each `Mods/Workshop/<item>/multiplayer/<stem>.json`'s title
/// (the name a server's status gives its map: "Albatross Battle Sandtrap", S1) and its stem (D48).
fn mod_maps(content: &std::path::Path, item: u64) -> Vec<String> {
    let folder = content.join("Mods").join("Workshop").join(item.to_string()).join("multiplayer");
    let Ok(entries) = std::fs::read_dir(&folder) else { return Vec::new() };
    let mut maps = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ending| !ending.eq_ignore_ascii_case("json")) {
            continue;
        }
        if let Some(stem) = path.file_stem() {
            maps.push(stem.to_string_lossy().to_lowercase());
        }
        let title = std::fs::read(&path).ok().and_then(|bytes| {
            let value: serde_json::Value = serde_json::from_str(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}')).ok()?;
            let title = value.get("Title")?;
            title.as_str().map(str::to_string).or_else(|| title.get("Neutral").and_then(serde_json::Value::as_str).map(str::to_string))
        });
        if let Some(title) = title.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
            maps.push(title);
        }
    }
    maps
}

/// A mod's name: its installed copy's own title (`Mods/Workshop/<item>/ModInfo.json`), else its item number.
fn mod_name(content: &std::path::Path, item: u64) -> String {
    let path = content.join("Mods").join("Workshop").join(item.to_string()).join("ModInfo.json");
    let title = std::fs::read(&path).ok().and_then(|bytes| {
        let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string();
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        let title = value.get("Title")?;
        title.as_str().map(str::to_string).or_else(|| title.get("Neutral").and_then(serde_json::Value::as_str).map(str::to_string))
    });
    title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Workshop item {item}"))
}
