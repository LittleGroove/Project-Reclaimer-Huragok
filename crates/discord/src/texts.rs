//! What the bot says, by key, as the Python version's `speakers.TEXTS` had it: the host can reword any of them
//! (`text`, a table of key to words, in the `discord` settings) and keep its `{placeholders}`. A placeholder the host
//! misspelled stays readable, never an error. Headings in the lore voice end with the Superintendent's own words
//! (`lore::NOTICES`, never paraphrased); `voice = "plain"` leaves them off.

use crate::settings::Settings;

/// Every text, by key.
pub const TEXTS: &[(&str, &str)] = &[
    // Moderation
    ("moderation.kick", "{by} kicked {player}{lasting}{reason}"),
    ("moderation.ban", "{by} banned {player}{lasting}{reason}"),
    ("moderation.mute", "{by} muted {player}{lasting}{reason}"),
    ("moderation.unmute", "{by} unmuted {player}{reason}"),
    ("moderation.unban", "{by} unbanned {player}{reason}"),
    ("moderation.pardon", "{by} let {player} back{reason}"),
    ("moderation.warn", "{by} warned {player}{reason}"),
    // An event rule's kick or mute: its reason says it whole ("removed by rule “…”: …"), never worded as staff's
    ("moderation.rule", "{player} {reason}{lasting}"),
    ("moderation.failed", "Didn't work: {what}{why}"),
    ("moderation.case", "case"),
    ("moderation.picked", " · picked as {handle}"),
    ("moderation.how", " · {how}"),
    ("moderation.record", "Their record"),
    ("moderation.said", "What they said before it"),
    ("moderation.notes", "What staff have written"),
    ("record.none", "Nothing on record"),
    // Vergil
    ("vergil.strike", "{player} got strike {number} for {rule}: {action}"),
    ("vergil.strike_by", "{by} gave {player} strike {number} for {rule}: {action}"),
    ("vergil.would", "Vergil's only watching: {player} would get strike {number} for {rule}: {action}"),
    ("vergil.everywhere", " on every server"),
    ("vergil.name_kick", "Kicked {player} for their name ({caught})"),
    ("vergil.said", "What they said"),
    ("vergil.why", "Why"),
    ("vergil.heard", "{player} said a word on {rule}, a list that only reports: nothing was done in game, it's yours to decide"),
    ("vergil.name_asked", "{player} joined with a name that has a word on {rule} in it, a list that only reports: nobody was kicked. Ban the name, or allow it?"),
    ("vergil.name_banned", "{by} banned the name {name}"),
    ("vergil.name_allowed", "{by} allowed the name {name}"),
    ("vergil.pardon", "{by} took {strikes} off {player}{reason}"),
    // Votes
    ("vote.called", "{by} called a vote: {subject}"),
    ("vote.passed", "The vote passed: {subject}"),
    ("vote.failed", "The vote failed: {subject}"),
    ("vote.cancelled", "The vote was cancelled: {subject}"),
    // Alerts and servers
    ("alert.crashed", "The server stopped by itself: {why}. The Superintendent is starting it again"),
    ("alert.game_crashed", "Its game crashed ({class}): {why}{dropped}. Project Reclaimer is starting it again.{fault}"),
    ("alert.game_back", "Its game is back"),
    ("alert.faulted", "It keeps failing: {why}"),
    ("alert.hung", "It's stopped answering"),
    ("alert.start_failed", "It wouldn't start: {why}"),
    ("alert.check_failed", "It wasn't restarted ({reason}), so it's left running as it was: {why}. Put that right, then restart it."),
    ("alert.check_failed_stopped", "It wasn't working ({reason}) and can't be restarted, so it's stopped, and stays stopped until that's put right: {why}. Then start it."),
    ("alert.health", "The watchdog says it's {level}: {reasons}"),
    ("alert.restart_loop", "It's been restarted {count} times in the last hour, by Huragok or after a crash: its history says why each time. The Superintendent keeps starting it again"),
    ("alert.part_back", "The Discord bot had been switched off for a while, and it's back. Nothing that happened meanwhile was posted: the log says why it went off"),
    ("alert.huragok_started", "Huragok {version} is running"),
    ("alert.update_available", "Huragok {version}{beta} is out: {page}."),
    ("alert.update_how", "Install it on the window's Huragok page, or with `huragok update`: the servers keep running while it updates."),
    ("alert.update_installs_itself", "It installs by itself at the next quiet moment (updates.auto): the servers keep running while it updates."),
    ("alert.update_failed", "Huragok couldn't update to {version}: {why}"),
    ("alert.update_put_back", "Huragok {version} didn't start ({why}), so {back} was put back and started again. {version} isn't tried again by itself."),
    ("alert.tries_again", "It tries again {when}."),
    ("alert.stopped_by", "Stopped by {who}"),
    ("alert.recovered", "It's back after {minutes}"),
    ("alert.healthy_again", "The watchdog says it's healthy again"),
    ("alert.calmed", "The restarts have calmed down"),
    ("alert.rcon_sign_in", "Huragok can't sign in to this server's console: {why}"),
    ("alert.signed_in", "Huragok is signed in to its console again"),
    ("server.started", "It's up"),
    ("server.adopted", "Huragok picked it up, already running"),
    ("server.stopped", "It's stopped"),
    ("server.restarted", "It restarted{reason}"),
    ("server.restart_planned", "A restart is planned {when}{reason}"),
    ("server.countdown", "{reason}: {when}"),
    ("server.now", "now"),
    // Joins and the watch list
    ("join.first", "{player} joined for the first time"),
    ("join.joined", "{player} joined"),
    ("join.back", "{player} is back after a long time away"),
    ("join.left", "{player} left"),
    ("join.refused", "{player} was turned away: {reason}"),
    ("join.new_name", "{player} is back under a new name (last seen as {was})"),
    ("watch.anti_cheat", "The anti-cheat acted on {player}: {what}"),
    ("watch.flagged", "{player} is on, flagged {flag}{why}"),
    ("watch.back", "{player} is back, {minutes} after being kicked ({by}{reason})"),
    ("watch.lookalike", "{player} has a name like a member of staff's: {staff}"),
    ("watch.quiet", "{player} is new here, with only {players} on"),
    // Calls, reports, requests
    ("calls.called", "{player} is calling for an admin{why}"),
    ("calls.recent", "The last of the chat"),
    // Findings (D35)
    ("findings.found", "{what} (finding {number})"),
    ("findings.detail", "What's behind it"),
    ("findings.before", "The chat before it"),
    ("findings.gaps", "Missing from it"),
    ("findings.unverified", "Unverified"),
    ("findings.unverified_why", "Read from what Project Reclaimer's version couldn't be checked on: {why}"),
    ("findings.acted", "Acted on"),
    ("findings.seen", "Seen by {who}: nothing more needed"),
    ("reports.made", "{reporter} ({record}) reported {player}{why}"),
    ("reports.message", "{reporter} ({record}) reported a message by {author} in {channel}{why}\n{link}"),
    ("reports.record", "{made}, {upheld} acted on"),
    ("reports.first", "their first report"),
    ("reports.the_message", "The message"),
    ("reports.no_text", "(no text)"),
    ("reports.many", "{people} different people have reported {player} within {minutes} minutes: {ticket}"),
    ("reports.thanks", "Thanks: the staff have your report{of}."),
    ("reports.sent", "Sent."),
    ("reports.already", "You've reported {player} already: the staff have it."),
    ("reports.added", "{who} adds: {why}"),
    ("reports.added_answer", "Added to your report."),
    ("reports.proof", "What {who} sent with {ticket}"),
    ("alert.warning", "{text}{fix}"),
    ("reports.proof_line", "{who} sent [{name}]({link})"),
    ("reports.proof_link", "{who} added a file that's too big, or isn't a picture or a clip, to keep: [{name}]({link})"),
    ("reports.too_soon", "You reported someone a moment ago. You can report again {when}."),
    ("reports.too_many", "The staff have several of your reports already: give them a chance to get through those."),
    ("reports.off", "That can't reach the staff just now. Try later, or ask a member of staff."),
    ("reports.no_such_player", "No player called {player} has been seen here. Pick from the list, or check the spelling."),
    ("reports.several", "More than one player goes by {player}. Pick the one you mean from the list if they're on, or tell a member of staff."),
    ("reports.form_title", "Report this message"),
    ("reports.form_why", "Why"),
    ("reports.told_acted", "The staff acted on your report of {player}."),
    ("reports.told_dismissed", "The staff looked at your report of {player}, and took it no further."),
    ("requests.asked", "{by} (on probation) asks, request {slot}: {what}"),
    ("requests.ban_asked", "{by} asks an admin, request {slot}: {what}. Its next step is the ban for good, which only an admin gives"),
    // Appeals
    ("appeals.made", "{member} appeals {what} on {player}"),
    ("appeals.about_ban", "the ban"),
    ("appeals.about_kick", "the kick"),
    ("appeals.about_mute", "the mute"),
    ("appeals.the_case", "The case"),
    ("appeals.case", "Case {number}: {what} by {by} {when}{why}"),
    ("appeals.lifted", "{who} accepted the appeal"),
    ("appeals.shortened", "{who} accepted part of it: {length} from now{why}"),
    ("appeals.denied", "{who} denied the appeal{why}"),
    ("appeals.no_dm", "They couldn't be told: they don't take DMs from here"),
    ("appeals.told_closed", "Your appeal in **{discord}** about {what} on {player} was closed by the staff: there's nothing more to do on it."),
    ("appeals.told_lifted", "Your appeal in **{discord}** was accepted: {what} on {player} is lifted."),
    ("appeals.told_shortened", "Your appeal in **{discord}** was partly accepted: {what} on {player} now ends {length} from now{why}"),
    ("appeals.told_denied", "Your appeal in **{discord}** about {what} on {player} was denied{why}"),
    ("appeals.form_title", "Your appeal"),
    ("appeals.sent", "Sent: the staff have it."),
    ("appeals.will_hear", "You'll hear by DM once they've decided, as long as your DMs are open."),
    ("appeals.nowhere", "That can't reach the staff just now. Try later, or ask a member of staff."),
    ("appeals.off", "Appeals aren't switched on here."),
    ("appeals.nothing", "Nothing that can be appealed stands against {who}. Your name has to be in full, as it is in game."),
    ("appeals.which", "More than one player has gone by {who}, with something against them: {players}. Give the start of your player ID instead (the 8 characters after the name), or the code from your ban's message."),
    ("appeals.already", "There's already an appeal with the staff for {player}, sent {when}. They'll answer that one first."),
    ("appeals.too_soon", "Your last appeal on this has been decided. You can appeal it again {when}."),
    ("appeals.no_more", "The staff have turned this down, and aren't taking any more appeals on it."),
    ("appeals.again_when", "they can appeal again {when}"),
    ("appeals.again_never", "no more appeals on this"),
    ("appeals.told_again", "You can appeal again {when}."),
    ("appeals.told_never", "They aren't taking any more appeals on this."),
    ("appeals.with_code", "with their code"),
    ("appeals.name_only", "with only a name"),
    ("appeals.code_needed", "That needs the code from your ban's message. Without one, Contact the staff."),
    ("appeals.not_here", "What stands against them is {what}, and that can't be appealed here."),
    // Contact
    ("contact.title", "Contact the staff"),
    ("contact.button", "Contact the staff"),
    ("contact.card", "Need the staff for something? This opens a private thread between you and them."),
    ("contact.what", "Message"),
    ("contact.form_category", "What it's about"),
    ("contact.opened", "{member} needs the staff{category}"),
    ("contact.sent", "Your thread is here: {thread}"),
    ("contact.failed", "That couldn't be opened. Try again in a while, or ask a member of staff directly."),
    ("contact.off", "That isn't switched on here."),
    ("contact.already", "You have one open already: {thread}"),
    ("contact.too_soon", "You can open another {when}."),
    ("contact.closed", "{who} closed this."),
    ("contact.transcript", "What was said in {ticket}"),
    ("contact.transcript_line", "[Transcript]({link})"),
    ("contact.no_transcript", "No transcript: the bot needs Message Content Intent to read one back"),
    ("contact.transcript_failed", "No transcript: Discord wouldn't give it ({why})"),
    // Tickets
    ("ticket.number", "ticket {number}"),
    ("ticket.history", "What's happened"),
    ("ticket.earlier", "…and {count} earlier"),
    ("ticket.discussion", "Discussion: {thread}"),
    ("ticket.now", "Now"),
    ("ticket.about", "Who's this about?"),
    ("ticket.about_set", "{who} says this is about {player}"),
    ("ticket.noted", "{who} added a note"),
    ("ticket.discussing", "{who} started a discussion"),
    ("ticket.acknowledged", "{who} acknowledged this"),
    ("ticket.closed", "{who} closed this"),
    ("ticket.stale", "Nobody has touched this for {how_long}"),
    ("ticket.brought_back", "{who} brought this back"),
    ("ticket.moved", "That's back in play: [the ticket]({link})."),
    ("ticket.asked", "{who} asked for: {what}, as a request"),
    ("ticket.strike_pardoned", "{who} took {count} off{why}"),
    ("ticket.confirmed", "{who} confirmed it: {what}"),
    ("ticket.denied", "{who} denied it{why}"),
    ("ticket.request_outcome", "Request {number}: {what}"),
    ("ticket.request_told", "Your request {number}: {what}"),
    ("ticket.opened", "{who} opened this ticket on {player}"),
    ("ticket.dismissed", "{who} dismissed it"),
    ("ticket.name_banned", "{who} banned the name"),
    ("ticket.name_allowed", "{who} allowed the name"),
    // Buttons
    ("button.mute", "Mute"),
    ("button.unmute", "Unmute"),
    ("button.kick", "Kick"),
    ("button.letback", "Let back"),
    ("button.ban", "Ban"),
    ("button.unban", "Unban"),
    ("button.whois", "Whois"),
    ("button.said", "Said"),
    ("button.note", "Add note"),
    ("button.thread", "Discuss"),
    ("button.acknowledge", "Acknowledge"),
    ("button.close", "Close"),
    ("button.dismiss", "Dismiss"),
    ("button.strike", "Strike"),
    ("button.warn", "Warn"),
    ("button.pardonstrike", "Clear strikes"),
    ("button.confirm", "Confirm"),
    ("button.deny", "Deny"),
    ("button.lift", "Lift it"),
    ("button.shorten", "Shorten it"),
    ("button.appealagain", "Let them appeal again"),
    ("button.banthename", "Ban the name"),
    ("button.allowname", "Allow name"),
    ("button.server", "Server"),
    // Linking
    ("link.off", "Linking isn't switched on here."),
    ("link.how", "Type **!link** on any of the servers: you're told a code there, privately. Then `/link` it here, within {minutes} minutes."),
    ("link.linked", "Linked: **{player}** is you. On the stats you show as {shown}."),
    ("link.status", "You're linked to **{player}**. On the stats you show as {shown}. `/link show` changes that; `/unlink` undoes it."),
    ("link.no_code", "That code isn't one, or it's been used or run out. Type **!link** in game for a new one."),
    ("link.member_taken", "You're linked to **{player}** already: `/unlink` that first."),
    ("link.player_taken", "**{player}** is linked to someone else's account here. If that isn't right, ask the staff."),
    ("link.not_linked", "You aren't linked yet. Type **!link** in game for a code."),
    ("link.shown_as", "On the stats you show as {shown} now."),
    ("game.report", "{what}: {result} · {players} played"),
    ("game.started", "{what} · {players} playing"),
    ("game.ended", "{what}: over after {minutes} · {players} played"),
    ("game.season_started", "{season} has begun{until}. Red against Blue starts again at 0 – 0"),
    ("game.season_ended", "{season} is over: {score}{ties}. {outcome}"),
    ("link.shown_discord", "your name here"),
    ("link.shown_game", "your name in game"),
    ("link.shown_both", "both names"),
    ("link.unlinked", "Unlinked from **{player}**: your stats show under your name in game again."),
    ("link.unlinked_them", "Unlinked {member} from **{player}**."),
    ("link.only_staff", "Only the staff undo links here: ask one."),
    ("link.not_staff", "Undoing someone else's link is for admins."),
    ("link.too_many", "That's a few wrong codes in a row: wait ten minutes, then try the one **!link** told you in game."),
    ("link.told", "You're linked to {member} on Discord: your stats show under that name there."),
    ("link.faculty_sure", "That code is **{player}**'s in game. As faculty of this bot, linking makes **{player}** faculty in game too: the most powerful rank anyone else can give (every command on everyone but the host, admins made and unmade). Is **{player}** you?"),
    ("link.not_linked_then", "Not linked. If someone gave you that code, their account would have been made faculty."),
    // Audit
    ("audit.note.add", "{who} wrote a note on {player}"),
    ("audit.note.remove", "{who} took a note off {player}"),
    ("audit.flag.set", "{who} flagged {player} {flag}"),
    ("audit.flag.clear", "{who} took the {flag} flag off {player}"),
    ("audit.claim", "{who} claimed the bot and is faculty now"),
    ("audit.setup", "{who}: {what}"),
    ("audit.power", "{who} asked for {what} on {server}"),
    ("audit.link", "{who} linked their account to {player}"),
    ("audit.unlink", "{who} unlinked {member} from {player}"),
    // Tests
    ("test.superintendent", "A test from Huragok: the servers' news looks like this."),
    ("test.vergil", "A test from Huragok: moderation looks like this."),
    ("test.huragok", "A test from Huragok: updates and setup look like this."),
    // The feed channel (D4)
    ("feed.notice", "This channel shows **{server}** as if you were in the game: chat, joins and leaves, games, votes and moderation. It's for watching: anything typed here does nothing. Act on what you see with the usual commands."),
];

/// The text for `key`: the host's words (`text`) over the default, its placeholders filled in. One the host
/// misspelled stays as it was written.
pub fn say(settings: &Settings, key: &str, values: &[(&str, &str)]) -> String {
    let own = settings.get("text").get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
    let words = own.unwrap_or_else(|| TEXTS.iter().find(|(k, _)| *k == key).map_or_else(|| key.to_owned(), |(_, w)| (*w).to_owned()));
    fill(&words, values)
}

/// `{name}` filled in; one not given stays `{name}`; `{{` and `}}` are braces.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    name.push(c);
                }
                match values.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) if closed => out.push_str(value),
                    _ => {
                        out.push('{');
                        out.push_str(&name);
                        if closed {
                            out.push('}');
                        }
                    }
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// A card's heading: what it is at a glance, then the Superintendent's sign (the lore voice), so staff work from
/// what it says and the theme stays.
pub fn heading(settings: &Settings, notice: &str, plain: &str) -> String {
    match lore::notice_text(notice) {
        Some(words) if settings.text("voice") != "plain" => format!("{plain} · {words}"),
        _ => plain.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn the_hosts_words_keep_their_placeholders_and_a_misspelled_one_stays_readable() {
        let settings = Settings::read(&[("text".into(), "{\"ticket.closed\": \"{who} put it to bed {whom}\"}".into())], &[]);
        assert_eq!(say(&settings, "ticket.closed", &[("who", "Mo")]), "Mo put it to bed {whom}");
        assert_eq!(say(&settings, "ticket.acknowledged", &[("who", "Mo")]), "Mo acknowledged this");
        assert_eq!(fill("{{literal}} {a}", &[("a", "1")]), "{literal} 1");
    }

    #[test]
    fn a_heading_ends_with_the_superintendents_own_words_unless_the_voice_is_plain() {
        let lore_voice = Settings::default();
        assert_eq!(heading(&lore_voice, "emergency", "Crashed"), "Crashed · METROPOLITAN EMERGENCY!");
        let plain = Settings::read(&[("voice".into(), "\"plain\"".into())], &[]);
        assert_eq!(heading(&plain, "emergency", "Crashed"), "Crashed");
    }

    #[test]
    fn every_text_the_bot_says_by_name_is_there() {
        // A key that isn't here is said as the key itself: a strike's line ended "vergil.everywhere", a name kick's
        // card was "vergil.name_kick"
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for line in source.lines() {
                let mut rest = line;
                while let Some(at) = rest.find("say(") {
                    rest = &rest[at + 4..];
                    let Some(comma) = rest.find(", \"") else { break };
                    let after = &rest[comma + 3..];
                    let key: String = after.chars().take_while(|c| c.is_ascii_lowercase() || *c == '.' || *c == '_').collect();
                    if after[key.len()..].starts_with('"') && key.contains('.') && !TEXTS.iter().any(|(k, _)| *k == key) {
                        missing.push(format!("{}: {key}", path.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn every_key_is_there_once() {
        let mut keys: Vec<&str> = TEXTS.iter().map(|(k, _)| *k).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(before, keys.len());
    }
}
