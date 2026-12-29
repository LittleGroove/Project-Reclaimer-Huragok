//! An event rule's post (E9, `design/rules-engine.md`): the host's own words, their placeholders filled in here with
//! the values Vergil found, each cleaned as a player's words are (no formatting of their own, no address: a name can't
//! head the post or hide a link; audit 2026-12-07, D3), posted in the channel the rule names through the bot's outbox like everything else (its pace, its refusal guard), never through a
//! webhook (D1), and with no one pinged (allowed mentions none). At most [`MOST_WAITING`] rule posts wait: one past them
//! is dropped and said in the rule's run, never queued (a backlog would only be stale).

use std::collections::BTreeMap;

use serde_json::json;

use crate::bot::{Bot, Cx, Phase, Then};
use crate::outbox::{Priority, Queued};
use crate::rest::{Call, Method};

/// The most rule posts waiting at once (counting those on their way).
pub const MOST_WAITING: usize = 20;
/// What a rule's post is, in the outbox (and the log).
const WHAT: &str = "a rule's post";
/// What a rule's direct message is, in the outbox (and the log): at most [`MOST_WAITING`] wait, as posts do.
const DM_WHAT: &str = "a rule's direct message";

impl Bot {
    /// A rule's post put in the outbox for its channel: whether it was taken, or why not. `template` is the rule's
    /// own words, filled in here from `values`.
    pub fn rule_post(&mut self, cx: &Cx<'_>, channel: &str, template: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
        if self.settings.mode() != "bot" || matches!(self.phase, Phase::Off) {
            return Err("the Discord bot isn't on".to_owned());
        }
        let id = self.channel_id(channel);
        if id.is_empty() {
            return Err("no such channel".to_owned());
        }
        if self.blocked.contains_key(&format!("channel:{id}")) {
            return Err("Discord refused the bot that channel".to_owned());
        }
        if self.waiting_as(WHAT) >= MOST_WAITING {
            return Err(format!("{MOST_WAITING} rule posts are waiting already"));
        }
        // Nobody's pinged either way (allowed mentions none): the host's own words stay as they wrote them
        let text = vergil::event_rules::fill(template, |name| values.get(name).map(|value| crate::clean::clean(value)));
        let text = crate::clean::cut(text.trim(), 1900);
        if text.is_empty() {
            return Err("there was nothing to post".to_owned());
        }
        let body = json!({"content": text, "allowed_mentions": {"parse": []}});
        let call = Call::new(Method::Post, format!("channels/{id}/messages"), Some(body));
        self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{id}"), WHAT, Then::Nothing).tagged(format!("channel:{id}")));
        Ok(())
    }

    /// A rule's Discord direct message (E9's tier B `dm`) to the member a player linked, filled in and cleaned as a post
    /// is, nobody pinged: whether it was taken, or why not. They may not take DMs from the server; Discord's refusal is
    /// the bot's to log, as any DM's.
    pub fn rule_dm(&mut self, cx: &Cx<'_>, member: &str, template: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
        if self.settings.mode() != "bot" || matches!(self.phase, Phase::Off) {
            return Err("the Discord bot isn't on".to_owned());
        }
        if member.is_empty() || !member.bytes().all(|b| b.is_ascii_digit()) {
            return Err("their link names no Discord member".to_owned());
        }
        if self.waiting_as(DM_WHAT) >= MOST_WAITING {
            return Err(format!("{MOST_WAITING} rule messages are waiting already"));
        }
        let text = vergil::event_rules::fill(template, |name| values.get(name).map(|value| crate::clean::clean(value)));
        let text = crate::clean::cut(text.trim(), 1900);
        if text.is_empty() {
            return Err("there was nothing to send".to_owned());
        }
        self.dm(cx, member, json!({"content": text, "allowed_mentions": {"parse": []}}), DM_WHAT, None);
        Ok(())
    }
}
