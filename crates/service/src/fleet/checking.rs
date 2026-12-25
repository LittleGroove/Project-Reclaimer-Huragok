//! Checking an address (the ONI RCON package's P13 and C6): why someone can or can't join. Every server whose console
//! is up is asked `vpn <IP>` (which list it's on, if any; allowed through; local) and `vpn` (the block on, a list
//! loaded, `fail_closed`), at once, and Huragok's own ban list is looked at; one answer comes back, each server's word
//! said once (`vergil::vpn::check_text`). Behaviour from ONI RCON's spec, `design/oni-rcon/04` (F4 CHECK IP).
//!
//! Addresses are private: the answer says "that address", the log never names it, and it goes only to whoever asked
//! (the local connection's window or terminal, or a staff member's private Discord answer). Never in game: an
//! address typed in chat is read by everyone on (`vergil::command::NOT_IN_GAME`).

use std::time::{Duration, Instant};

use superintendent::Level;
use vergil::vpn::{Checked, check_text};

use super::Fleet;
use crate::ipc::Reply;
use crate::say::from;
use crate::unit::Msg;

/// How long a check waits for every server (each console's own wait is 10 s).
pub const CHECK_LIMIT: Duration = Duration::from_secs(20);

/// Who a check answers.
pub enum Asker {
    /// The local connection: the window or the terminal.
    Local(tokio::sync::oneshot::Sender<Reply>),
    /// A staff member on Discord: the bot's ask, answered in private.
    Discord(u64),
}

/// One address being checked.
pub struct Checking {
    /// Its number, as each server's answer comes back with it.
    number: u64,
    asker: Asker,
    /// Huragok's own ban on the address, by its case.
    banned: Option<i64>,
    /// Servers still to answer.
    waiting: Vec<String>,
    /// What each said.
    checked: Vec<Checked>,
    since: Instant,
}

impl Fleet {
    /// An address checked (P13), for `by`: answered once every server whose console is up has said.
    pub(super) fn check_begin(&mut self, ip: &str, by: &str, asker: Asker) {
        let ip = ip.trim();
        if ip.parse::<std::net::IpAddr>().is_err() {
            let text = "That isn't an address: give one as players' addresses are written (203.0.113.5, or an IPv6 one).";
            self.check_answer(asker, false, text);
            return;
        }
        let now = self.now().wall.as_second();
        let banned = vergil::Book::new(self.store.conn())
            .standing_on(&["ban", "kick"], ip, now)
            .ok()
            .and_then(|rows| rows.into_iter().filter(|r| r.ip.is_some()).find_map(|r| r.action));
        let by_name = if by.trim().is_empty() { "Host" } else { by.trim() };
        self.say(from::VERGIL, Level::Info, None, "vpn", &format!("{by_name} checked an address on every server's VPN lists"));
        self.checks_made += 1;
        let number = self.checks_made;
        let mut waiting = Vec::new();
        for unit in &self.units {
            let Some(rcon) = unit.console() else { continue };
            let name = unit.found.name.clone();
            waiting.push(name.clone());
            let (tx, address, by) = (self.tx.clone(), ip.to_owned(), by_name.to_owned());
            self.rt.spawn(async move {
                let one = rcon.command("vpn", &[&address], Some(&by)).await;
                let all = rcon.command("vpn", &[], Some(&by)).await;
                let checked = match (one, all) {
                    (Ok(one), Ok(all)) if one.ok && all.ok => Checked::read(&name, &one.data, &all.data),
                    (Ok(one), _) if !one.ok => Checked::failed(&name, &format!("its console said: {}", one.text.trim())),
                    (_, Ok(all)) if !all.ok => Checked::failed(&name, &format!("its console said: {}", all.text.trim())),
                    (Err(error), _) | (_, Err(error)) => Checked::failed(&name, &error.to_string()),
                    _ => Checked::failed(&name, "no answer"),
                };
                let _ = tx.send(Msg::IpChecked { number, checked: Box::new(checked) });
            });
        }
        let checking = Checking { number, asker, banned, waiting, checked: Vec::new(), since: Instant::now() };
        if checking.waiting.is_empty() {
            self.check_done(checking);
        } else {
            self.checks.push(checking);
        }
    }

    /// One server's word on an address being checked.
    pub(super) fn ip_checked(&mut self, number: u64, checked: Checked) {
        let Some(index) = self.checks.iter().position(|c| c.number == number) else { return };
        let check = &mut self.checks[index];
        check.waiting.retain(|name| *name != checked.server);
        check.checked.push(checked);
        if check.waiting.is_empty() {
            let check = self.checks.remove(index);
            self.check_done(check);
        }
    }

    /// Each tick: a check whose servers haven't all said within [`CHECK_LIMIT`] is answered with what's in (the others
    /// "couldn't say"); one nobody waits for any more is let go.
    pub(super) fn checks_tick(&mut self) {
        let mut index = 0;
        while index < self.checks.len() {
            let gone = matches!(&self.checks[index].asker, Asker::Local(reply) if reply.is_closed());
            if gone {
                self.checks.remove(index);
                continue;
            }
            if self.checks[index].since.elapsed() >= CHECK_LIMIT {
                let mut check = self.checks.remove(index);
                for name in std::mem::take(&mut check.waiting) {
                    check.checked.push(Checked::failed(&name, "no answer in time"));
                }
                self.check_done(check);
                continue;
            }
            index += 1;
        }
    }

    fn check_done(&mut self, mut check: Checking) {
        check.checked.sort_by(|a, b| a.server.cmp(&b.server));
        let (_, text) = check_text(&check.checked, check.banned);
        self.check_answer(check.asker, true, &text);
    }

    /// The answer, to whoever asked: `ok` once the check was made (whether the address gets in is in the words).
    fn check_answer(&mut self, asker: Asker, ok: bool, text: &str) {
        match asker {
            Asker::Local(reply) => {
                let _ = reply.send(Reply { ok, message: text.to_owned(), ..Reply::default() });
            }
            Asker::Discord(ask) => {
                let reply = vergil::LocalReply { ok, message: text.to_owned(), listed: Vec::new() };
                let clock = vergil::Clock { mono: Instant::now(), wall: superintendent::jiff::Timestamp::now().as_second() };
                self.discord.answered(&discord::Cx { db: self.store.conn(), clock }, ask, reply);
            }
        }
    }
}
