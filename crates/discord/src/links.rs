//! Linking: a player in game and a member of the Discord shown to be the same person (the Python version's
//! `links.py`). `!link` in game tells the player a code, privately; `/link code` here ties the two. That way round
//! because game chat is public: a code from Discord typed in game could be pasted by someone tricked into it, tying
//! their record (and their rank's role) to a stranger's account. A code works once, for `link.code_minutes`; a
//! player gets 3 an hour; a member's wrong codes wait after 5 in 10 minutes. One player, one member.
//!
//! Faculty of the bot whose account is linked are faculty in game too, asked first ("Is this you?"): the only way to
//! faculty but the host's own hand. Undoing the link gives back the rank the claim took, only while the claim's own
//! grant still stands: any later change to their rank, from anywhere, ends that (decided 4 December 2026).

use serde_json::json;
use vergil::Rank;
// The note a claim's faculty carries, and an unlink looks for: Vergil's, as its `Book::set_rank` clears it
use vergil::rank::CLAIMED;

use crate::bot::{Bot, Cx};
use crate::clean::clean;
use crate::model::Interaction;
use crate::store;
use crate::texts::say;

/// None that read as another: no I, O, 0 or 1.
const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// A code's letters.
const CODE_LETTERS: usize = 6;
/// Codes a player gets an hour.
const CODES_AN_HOUR: usize = 3;
/// Wrong codes before a member waits.
const WRONG_CODES: usize = 5;

/// The player a member is linked to: (player ID, their name then).
pub fn player_of(conn: &db::rusqlite::Connection, member: &str) -> Option<(String, String)> {
    if member.is_empty() {
        return None;
    }
    conn.query_row("SELECT p.player_id, p.name FROM links l JOIN players p ON p.id = l.player WHERE l.member = ?1", [member], |r| Ok((r.get(0)?, r.get(1)?))).ok()
}

/// The member a player is linked to.
pub fn member_of(conn: &db::rusqlite::Connection, player: &str) -> Option<String> {
    conn.query_row("SELECT l.member FROM links l JOIN players p ON p.id = l.player WHERE p.player_id = ?1", [player.to_lowercase()], |r| r.get(0)).ok()
}

/// What was typed, as a code: spaces, dashes and case don't matter.
fn tidy_code(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase()
}

fn shown_code(code: &str) -> String {
    if code.len() == CODE_LETTERS { format!("{}-{}", &code[..3], &code[3..]) } else { code.to_owned() }
}

impl Bot {
    /// `!link` in game: a code, told only to them.
    pub(crate) fn link_code(&mut self, cx: &Cx<'_>, ask: &vergil::BotAsk) -> String {
        if let Some(member) = member_of(cx.db, &ask.id) {
            let _ = member;
            return "You're linked on Discord already: /unlink there undoes it.".to_owned();
        }
        let asked = store::cooldowns_like(cx.db, &format!("linkcode:{}:", ask.id), cx.clock.wall).unwrap_or_default();
        if asked.len() >= CODES_AN_HOUR {
            return "That's three codes in an hour: use the last one you were told, or ask again later.".to_owned();
        }
        let Some(key) = store::player_key(cx.db, &ask.id, &ask.name, cx.clock.wall) else { return String::new() };
        let minutes = self.settings.number("link.code_minutes").clamp(1.0, 1440.0);
        let _ = cx.db.execute("DELETE FROM link_codes WHERE player = ?1", [key]); // the one before it no longer works
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        sha2::Digest::update(&mut hasher, format!("{}{}{:?}{}", ask.id, cx.clock.wall, std::time::Instant::now(), asked.len()).as_bytes());
        let digest = sha2::Digest::finalize(hasher);
        let code: String = digest.iter().take(CODE_LETTERS).map(|b| LETTERS[*b as usize % LETTERS.len()] as char).collect();
        let _ = cx.db.execute("INSERT OR REPLACE INTO link_codes (code, player, expires) VALUES (?1, ?2, ?3)", db::rusqlite::params![code, key, cx.clock.wall + (minutes * 60.0) as i64]);
        let _ = store::set_cooldown(cx.db, &format!("linkcode:{}:{}", ask.id, asked.len() + 1), Some(cx.clock.wall + 3600));
        let guild = self.facts.guild.as_ref().map(|g| format!("in {} on Discord", g.name)).unwrap_or_else(|| "on Discord".to_owned());
        let text = format!("Your link code is {}: {guild}, type /link {} within {minutes} minutes. Only you can see this.", shown_code(&code), shown_code(&code));
        lore::callout("link code", &text).unwrap_or(text)
    }

    /// `/link [code] [show]`.
    pub(crate) fn link_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.settings.on("link.enabled") {
            self.answer(cx, i, &say(&self.settings, "link.off", &[]), None);
            return;
        }
        let member = i.who();
        let id = member.id();
        let show = i.option("show");
        let code = i.option("code");
        if !show.is_empty() {
            let changed = cx.db.execute("UPDATE links SET shown = ?2 WHERE member = ?1", db::rusqlite::params![id, show]).unwrap_or(0) > 0;
            let text = if changed { say(&self.settings, "link.shown_as", &[("shown", &say(&self.settings, &format!("link.shown_{show}"), &[]))]) } else { say(&self.settings, "link.not_linked", &[]) };
            self.done_answer(cx, i, &text);
            return;
        }
        if code.trim().is_empty() {
            let text = match player_of(cx.db, &id) {
                Some((player, name)) => say(&self.settings, "link.status", &[("player", &clean(&self.name_of(cx, &player, &name))), ("shown", &self.how_shown(cx, &id))]),
                None => say(&self.settings, "link.how", &[("minutes", &self.settings.number("link.code_minutes").to_string())]),
            };
            self.look_answer(cx, i, &text);
            return;
        }
        if store::cooldowns_like(cx.db, &format!("linkwrong:{id}:"), cx.clock.wall).unwrap_or_default().len() >= WRONG_CODES {
            self.answer(cx, i, &say(&self.settings, "link.too_many", &[]), None);
            return;
        }
        let code = tidy_code(&code);
        let found: Option<(String, String)> = cx
            .db
            .query_row("SELECT p.player_id, p.name FROM link_codes c JOIN players p ON p.id = c.player WHERE c.code = ?1 AND c.expires > ?2", db::rusqlite::params![code, cx.clock.wall], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        let Some((player, name)) = found else {
            let wrong = store::cooldowns_like(cx.db, &format!("linkwrong:{id}:"), cx.clock.wall).unwrap_or_default().len();
            let _ = store::set_cooldown(cx.db, &format!("linkwrong:{id}:{}", wrong + 1), Some(cx.clock.wall + 600));
            self.answer(cx, i, &say(&self.settings, "link.no_code", &[]), None);
            return;
        };
        if let Some((mine, mine_name)) = player_of(cx.db, &id) {
            let text = if mine == player { say(&self.settings, "link.linked", &[("player", &clean(&name)), ("shown", &self.how_shown(cx, &id))]) } else { say(&self.settings, "link.member_taken", &[("player", &clean(&mine_name))]) };
            self.answer(cx, i, &text, None);
            return;
        }
        if member_of(cx.db, &player).is_some() {
            self.answer(cx, i, &say(&self.settings, "link.player_taken", &[("player", &clean(&name))]), None);
            return;
        }
        if crate::ranks::is_faculty(&self.settings, &id) && crate::ranks::in_game(&self.settings, Rank::Faculty) == Rank::Faculty {
            // Linking makes the player faculty in game: asked first, as someone could have given them the code
            let text = say(&self.settings, "link.faculty_sure", &[("player", &clean(&name))]);
            let buttons = json!([{"type": 1, "components": [
                {"type": 2, "style": 3, "label": "Yes, that's me", "custom_id": format!("huragok:link:yes:{code}")},
                {"type": 2, "style": 2, "label": "No", "custom_id": "huragok:link:no"}
            ]}]);
            self.answer_with(cx, i, json!({"content": text, "components": buttons}), None);
            return;
        }
        self.tie(cx, i, &code, &player, &name);
    }

    /// Faculty said the code's player is them.
    pub(crate) fn link_confirmed(&mut self, cx: &Cx<'_>, i: &Interaction, code: &str) {
        let found: Option<(String, String)> = cx
            .db
            .query_row("SELECT p.player_id, p.name FROM link_codes c JOIN players p ON p.id = c.player WHERE c.code = ?1 AND c.expires > ?2", db::rusqlite::params![code, cx.clock.wall], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        let Some((player, name)) = found else {
            self.update(cx, i, json!({"content": say(&self.settings, "link.no_code", &[]), "components": []}));
            return;
        };
        // Faculty in game too, the rank they had kept in the note: only once the link is made (the player linked to
        // someone else meanwhile, or this member to another player, it isn't, and nobody's rank changes), while whoever
        // pressed is the bot's faculty, and faculty is faculty in game, as when they were asked (taken off
        // ranks.faculty meanwhile, or a press made up by hand, it's the link alone, as /link gives anyone; audit
        // 2026-12-07, C3)
        if !self.tie(cx, i, code, &player, &name) || !crate::ranks::is_faculty(&self.settings, &i.who().id()) || crate::ranks::in_game(&self.settings, Rank::Faculty) != Rank::Faculty {
            return;
        }
        let book = vergil::Book::new(cx.db);
        if let Ok(Some(row)) = book.player(&player) {
            let was = book.rank_of(row.key).unwrap_or(Rank::Player);
            if was < Rank::Faculty {
                let _ = book.set_rank(row.key, Rank::Faculty, "Discord", cx.clock.wall);
                let note = format!("{name}: faculty, {CLAIMED}{}", if was > Rank::Player { format!(" (was {})", was.word()) } else { String::new() });
                let _ = book.set_rank_note(row.key, Some(&note));
                self.roles_due = true;
                self.out.push(crate::bot::Effect::ReloadVergil);
            }
        }
    }

    /// The link made, and said: whether it was (the player or the member linked already, it isn't).
    fn tie(&mut self, cx: &Cx<'_>, i: &Interaction, code: &str, player: &str, name: &str) -> bool {
        let member = i.who();
        let Some(key) = store::player_key(cx.db, player, name, cx.clock.wall) else { return false };
        let names = json!({"player": name, "member": member.shown(), "seen": cx.clock.wall}).to_string();
        let tied = cx
            .db
            .execute("INSERT INTO links (player, member, shown, names, time, by_name) VALUES (?1, ?2, NULL, ?3, ?4, 'code')", db::rusqlite::params![key, member.id(), names, cx.clock.wall])
            .is_ok();
        let _ = cx.db.execute("DELETE FROM link_codes WHERE code = ?1", [code]);
        if !tied {
            self.answer(cx, i, &say(&self.settings, "link.player_taken", &[("player", &clean(name))]), None);
            return false;
        }
        self.roles_due = true;
        let who = self.who(cx, i);
        let line = say(&self.settings, "audit.link", &[("who", who.as_str()), ("player", self.tag(cx, player, name, false).as_str())]);
        self.audit(cx, "audit-link", &line);
        if let Some((server, _, _)) = self.on_now(player).first() {
            let text = say(&self.settings, "link.told", &[("member", &member.shown())]);
            self.out.push(crate::bot::Effect::Tell { server: *server, player: player.to_owned(), text });
        }
        let text = say(&self.settings, "link.linked", &[("player", &clean(name)), ("shown", &self.how_shown(cx, &member.id()))]);
        if i.kind == 3 { self.update(cx, i, json!({"content": text, "components": []})) } else { self.done_answer(cx, i, &text) }
        true
    }

    fn how_shown(&self, cx: &Cx<'_>, member: &str) -> String {
        let chosen: Option<String> = cx.db.query_row("SELECT shown FROM links WHERE member = ?1", [member], |r| r.get(0)).ok().flatten();
        let how = chosen.filter(|c| matches!(c.as_str(), "discord" | "game" | "both")).unwrap_or_else(|| self.settings.text("link.names"));
        say(&self.settings, &format!("link.shown_{how}"), &[])
    }

    /// `/unlink [member]`: their own (unless only staff may), or an admin undoing someone's.
    pub(crate) fn unlink_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        let me = i.who().id();
        let other = i.option("member");
        let rank = self.rank_of(cx, i);
        let target = if other.is_empty() || other == me {
            if self.settings.text("link.unlink") == "staff" && rank < Rank::Admin {
                self.answer(cx, i, &say(&self.settings, "link.only_staff", &[]), None);
                return;
            }
            me.clone()
        } else {
            if rank < Rank::Admin {
                self.answer(cx, i, &say(&self.settings, "link.not_staff", &[]), None);
                return;
            }
            other
        };
        let Some((player, name)) = player_of(cx.db, &target) else {
            self.answer(cx, i, &say(&self.settings, "link.not_linked", &[]), None);
            return;
        };
        if target != me {
            let theirs = vergil::Book::new(cx.db).rank_by_id(&player).unwrap_or(Rank::Player);
            if !vergil::rank::may_act_on(rank, theirs) {
                self.answer(cx, i, "That link is someone's of your rank or above: it's theirs, or a higher rank's, to undo.", None);
                return;
            }
        }
        let _ = cx.db.execute("DELETE FROM links WHERE member = ?1", [&target]);
        self.roles_due = true;
        // The faculty a claim gave goes with the link, and the rank it took comes back: only while the claim's own
        // grant still stands, which its note says. Any change to their rank since (the host's demotion in the window,
        // faculty given again there, the host rank, an import) cleared the note (`Book::set_rank`), so it's theirs and
        // stays: a Discord command never takes the host rank or undoes the host's choice (D24; the audit of 4 December
        // 2026; decided 4 December 2026: a rank's actions are granted only through an established link).
        // The rank still faculty is checked too, for a note some other way left behind. The note goes either way
        let book = vergil::Book::new(cx.db);
        if let Ok(Some(row)) = book.player(&player)
            && let Some(note) = book.rank_notes().ok().and_then(|notes| notes.get(&row.key).cloned())
            && note.contains(CLAIMED)
        {
            if book.rank_of(row.key).ok() == Some(Rank::Faculty) {
                let was = note.split("(was ").nth(1).and_then(|w| w.split(')').next()).and_then(Rank::parse).unwrap_or(Rank::Player);
                let _ = book.set_rank(row.key, was, "Discord", cx.clock.wall);
            }
            let _ = book.set_rank_note(row.key, None);
            self.out.push(crate::bot::Effect::ReloadVergil);
        }
        let who = self.who(cx, i);
        let line = say(&self.settings, "audit.unlink", &[("who", who.as_str()), ("member", &format!("<@{target}>")), ("player", self.tag(cx, &player, &name, false).as_str())]);
        self.audit(cx, "audit-link", &line);
        let text = if target == me { say(&self.settings, "link.unlinked", &[("player", &clean(&name))]) } else { say(&self.settings, "link.unlinked_them", &[("member", &format!("<@{target}>")), ("player", &clean(&name))]) };
        self.done_answer(cx, i, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_however_its_typed() {
        assert_eq!(tidy_code(" k7p-42q "), "K7P42Q");
        assert_eq!(shown_code("K7P42Q"), "K7P-42Q");
    }
}
