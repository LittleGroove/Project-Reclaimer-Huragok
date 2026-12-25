//! What Vergil does by the clock, once a second: voice toggles put back once their time is up (kept in the database,
//! so Huragok's restart can't leave voice off for good), the event rules' timers (interval messages are timer rules
//! since schema 11), every server's lists looked at against
//! Huragok's every ten minutes, 0.10's names asked for while they're missing, and what it keeps for moments forgotten
//! (X5).

use std::time::{Duration, Instant};

use super::{Cx, Level, Then, Vergil};
use crate::time::describe_time;

impl Vergil {
    /// Once a second.
    pub fn tick(&mut self, cx: &Cx<'_>) {
        self.stamp(cx);
        self.voice_due(cx);
        self.findings_tick(cx);
        self.balance_tick(cx);
        self.rules_tick(cx);
        let now = cx.clock.mono;
        if self.swept.is_none_or(|at| now.duration_since(at) >= super::SWEEP_EVERY) {
            self.swept = Some(now);
            let due: Vec<i64> = self
                .servers
                .values()
                .filter(|s| s.connected && s.checked.is_none_or(|at| now.duration_since(at) >= super::SWEEP_EVERY))
                .map(|s| s.id)
                .collect();
            for server in due {
                self.check_lists(cx, server);
            }
        }
        // 0.10 names a player a few seconds after they join: asked for every 5 s while one is missing (a minute at most)
        let nameless: Vec<i64> = self
            .servers
            .values()
            .filter(|s| {
                s.connected
                    && s.asked_names.is_none_or(|at| now.duration_since(at) >= super::NAMELESS_EVERY)
                    && s.players.values().any(|p| p.name.is_empty() && now.duration_since(p.since) < super::NAMELESS_FOR)
            })
            .map(|s| s.id)
            .collect();
        for server in nameless {
            if let Some(view) = self.servers.get_mut(&server) {
                view.asked_names = Some(now);
            }
            self.ask_players(server);
        }
        self.forget(now);
    }

    /// What only mattered for moments goes (X5): chat kept for split words, @numbers, cooldowns, names asked about,
    /// name kicks, mutes put back, the marks past their window.
    fn forget(&mut self, now: Instant) {
        let older = |at: &Instant, limit: Duration| now.duration_since(*at) < limit;
        self.memory.retain(|_, memory| memory.last_seen().is_some_and(|at| older(&at, crate::chat::FORGET_AFTER)));
        self.picks.retain(|_, (at, _)| older(at, super::PICKS_FOR));
        self.used.retain(|_, at| older(at, Duration::from_secs(60)));
        self.names_asked.retain(|_, at| older(at, Duration::from_secs(3600)));
        self.name_kicks.retain(|_, (_, at)| older(at, super::RETRY));
        self.put_back.retain(|_, at| older(at, super::RETRY));
        self.told.retain(|_, at| older(at, Duration::from_secs(30)));
        self.respawned.retain(|_, at| older(at, Duration::from_secs(60)));
        self.echoes.prune(now);
    }

    /// The voice toggles whose time is up, put back: only while the setting is still what the toggle made it
    /// (anyone changing it meanwhile wins), and a key only the toggles wrote taken out again so `[defaults]` applies.
    fn voice_due(&mut self, cx: &Cx<'_>) {
        let due = self.db("the voice toggles", cx.book.toggles_due(cx.clock.wall));
        for row in due {
            let label = match row.key.as_str() {
                "voice_global" => "global voice (V)",
                "voice_team" => "team voice (B)",
                "voice_proximity" => "proximity voice (N)",
                _ => "voice chat",
            };
            let before = row.before.unwrap_or(!row.value);
            let file = match cx.files.voice(row.server) {
                Ok(file) => file,
                Err(why) if !self.servers.contains_key(&row.server) => {
                    // A server Huragok forgot (its folder gone): nothing to put back, ever. Dropped and said once, never
                    // a warning a minute for good (the audit of 7 December 2026, A15)
                    self.log(Level::Warning, Some(row.server), "voice", format!("{label} can't be put back {}: {why}; this server isn't looked after any more, so its toggle is dropped", if before { "on" } else { "off" }));
                    let result = cx.book.drop_toggle(row.server, &row.key);
                    self.db("a voice toggle", result);
                    let result = cx.book.drop_toggled(row.server, &row.key);
                    self.db("a voice toggle", result);
                    continue;
                }
                Err(why) => {
                    // Tried again in a minute
                    self.log(Level::Warning, Some(row.server), "voice", format!("couldn't put {label} back {}: {why}", if before { "on" } else { "off" }));
                    let retry = crate::book::ToggleRow { until: cx.clock.wall + 60, ..row.clone() };
                    let result = cx.book.set_toggle(&retry);
                    self.db("a voice toggle", result);
                    continue;
                }
            };
            let (now_value, own_now, inherited) = file.keys.get(&row.key).copied().unwrap_or((true, false, true));
            let length = describe_time((row.until - row.time).max(1) as u64);
            // Whether the block set the key itself before the toggles first touched it
            let had_own = self.db("a voice toggle", cx.book.toggled(row.server, &row.key)).unwrap_or(row.had_own);
            if now_value != row.value {
                self.log(Level::Info, Some(row.server), "voice", format!("{label} was changed since {}'s toggle: left as it is", row.by_name));
                let result = cx.book.drop_toggle(row.server, &row.key);
                self.db("a voice toggle", result);
                if !had_own && !own_now {
                    // Its own key came out again (by hand): as before any toggle
                    let result = cx.book.drop_toggled(row.server, &row.key);
                    self.db("a voice toggle", result);
                }
                continue;
            }
            let take_out = !had_own && inherited == before;
            let result = cx.files.set_voice(row.server, &row.key, if take_out { None } else { Some(before) });
            if let Err(why) = result {
                self.log(Level::Warning, Some(row.server), "voice", format!("couldn't put {label} back: {why} (tried again in a minute)"));
                let retry = crate::book::ToggleRow { until: cx.clock.wall + 60, ..row.clone() };
                let result = cx.book.set_toggle(&retry);
                self.db("a voice toggle", result);
                continue;
            }
            let result = cx.book.drop_toggle(row.server, &row.key);
            self.db("a voice toggle", result);
            let result = if take_out {
                cx.book.drop_toggled(row.server, &row.key)
            } else {
                // Put back to a value [defaults] doesn't give: the key stays, and stays the toggles'
                cx.book.set_toggled(row.server, &row.key, had_own, cx.clock.wall)
            };
            self.db("a voice toggle", result);
            self.log(Level::Info, Some(row.server), "voice", format!("{label} back {} after {length} ({}'s toggle)", if before { "on" } else { "off" }, row.by_name));
            let line = format!("{}{} is {} after {length}.", label[..1].to_uppercase(), &label[1..], if before { "back on" } else { "off again" });
            let line = lore::callout(if before { "voice on" } else { "voice off" }, &line).unwrap_or(line);
            self.say(row.server, &line);
        }
    }

    /// Something is waited on for these servers: a `players` ask with nothing else to do with its answer.
    #[allow(dead_code)]
    fn nothing(&mut self, server: i64) {
        self.send(server, Vec::new(), None, false, Then::Nothing);
    }
}
