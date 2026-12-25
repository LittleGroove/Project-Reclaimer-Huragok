//! A line of chat read for its shape (D35, the findings' `call` and `accusation`): a player calling for staff or for
//! help, asking staff to remove someone, or saying someone cheats. Behaviour from ONI RCON's spec,
//! `design/oni-rcon/06` ("Chat calls for staff and accusations against a player"); the words and the shapes here are
//! Huragok's own.
//!
//! - **A sentence's shape, never a word in it**: "nice mod pack", "cheat codes on this map lol", "how do I votekick"
//!   and "help me grab the flag" are nothing.
//! - **Clauses**: a line is split at `.`, `!`, `?`, `;` and the word "but"; each clause is read on its own.
//! - **A clause that denies is dropped** before anything else (`not`, `no`, `never`, a `n't`, "no need", "never
//!   mind"): blunt on purpose, so "pls kick zed he is not moving" is nothing.
//! - **A request or a report wins**: the first clause that asks for someone's removal or says someone cheats is the
//!   answer; a call for staff only when no clause does, and a call for help only when no clause calls for staff.
//! - English only.

use unicode_normalization::UnicodeNormalization;

/// The longest line read: past it, the rest is left out.
pub const LONGEST: usize = 700;
/// The longest name a report or a request keeps of whom it's about.
pub const LONGEST_TARGET: usize = 80;

/// What a line of chat said, by its shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// A call for staff (`help`: for help, no staff named).
    Call {
        /// Only help was asked for.
        help: bool,
    },
    /// Someone named (or not) to staff.
    Accuses {
        /// Whom, as the words said them (`None`: nobody named, "there's a hacker on red").
        target: Option<String>,
        /// Asked removed, or said to cheat.
        how: Accusing,
    },
}

/// How a player was named to staff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accusing {
    /// Removed: `kick`, `ban` or `mute`.
    Remove(&'static str),
    /// Said to cheat (or to wreck the game: team killing, griefing).
    Cheats,
}

/// Who's on staff, as players say it.
const STAFF: &[&str] = &["admin", "admins", "mod", "mods", "moderator", "moderators", "staff", "adm1n", "admn"];
/// Words around a call that say nothing more: a greeting, a please, a hurry.
const GREET: &[&str] = &["hey", "hi", "hello", "yo", "oi", "ey", "um", "uh", "excuse", "sorry", "ok", "okay", "guys", "bro", "pls"];
const POLITE: &[&str] = &["please", "pls", "plz", "plox", "plis", "asap", "now", "quick", "quickly", "rn", "help", "urgently", "thanks", "thx", "ty", "lol"];
/// Words saying staff are about.
const PRESENT: &[&str] = &["on", "online", "here", "around", "about", "active", "awake", "available", "there", "in"];
/// a, an, any, some, the.
const ARTICLE: &[&str] = &["a", "an", "any", "some", "the"];
/// The three ways staff remove someone.
const REMOVE: &[(&str, &str)] = &[("kick", "kick"), ("votekick", "kick"), ("ban", "ban"), ("mute", "mute")];
/// The same, done: "should be muted".
const REMOVED: &[(&str, &str)] = &[("kicked", "kick"), ("banned", "ban"), ("muted", "mute")];
/// What a target can't be: the feature itself, or nobody in particular.
const NOT_A_PERSON: &[&str] = &[
    "button", "vote", "votes", "voting", "command", "commands", "feature", "function", "option", "menu", "system", "thing",
    "me", "myself", "us", "you", "yourself", "it", "everyone", "everybody", "all", "game", "server", "map", "lag",
    "connection", "everything", "there", "here", "your", "ur", "my", "his", "their", "our", "mic", "chat", "voice",
    "music", "sound", "audio", "hammer", "wave", "off", "out", "ass", "bot", "bots", "halo",
];
/// What a target can't start with: a verb, so "kick is bugged" is about the feature.
const LINKING: &[&str] = &[
    "is", "are", "was", "were", "be", "been", "being", "does", "do", "did", "works", "work", "should", "would", "could",
    "will", "can", "has", "have", "had", "needs", "seems", "broke", "broken",
];
/// Where a target's name ends and a reason or a please begins.
const TARGET_ENDS: &[&str] = &[
    "for", "because", "cause", "cuz", "coz", "cus", "bc", "since", "as", "he", "she", "they", "he's", "she's", "they're",
    "hes", "shes", "theyre", "its", "it's", "pls", "please", "plz", "plox", "now", "asap", "already", "lol", "lmao",
    "rn", "thanks", "thx", "ty", "too", "also", "and", "who", "that's", "thats", "from", "is", "keeps", "was", "has",
    "again",
];
/// Someone not named: "him", "this guy". A finding still, about nobody.
const UNNAMED: &[&str] = &[
    "him", "her", "them", "he", "she", "they", "this guy", "that guy", "this kid", "that kid", "this dude", "that dude",
    "this player", "that player", "the guy", "the kid", "this person", "that person", "someone", "somebody", "this one",
];
/// What starts a line without saying anything: dropped from the front of whom a report is about.
const FILLER: &[&str] = &[
    "omg", "lol", "lmao", "bro", "dude", "yo", "ok", "okay", "honestly", "srsly", "seriously", "ngl", "tbh", "imo",
    "wow", "man", "bruh", "guys", "hey", "admin", "admins", "mods", "mod", "staff", "i think", "i swear", "i bet",
    "pretty sure", "im pretty sure", "i'm pretty sure", "idk if", "i'm sure", "im sure",
];
/// The words of cheating (and of wrecking a game: team killing, griefing).
const CHEAT: &[&str] = &[
    "hacking", "hacker", "hackers", "hax", "haxing", "haxxing", "haxor", "cheating", "cheater", "cheaters", "aimbot",
    "aimbotting", "aimboting", "aimbotter", "aimbotters", "wallhack", "wallhacking", "wallhacks", "wallhacker", "walling",
    "spinbot", "spinbotting", "spinbotter", "triggerbot", "triggerbotting", "speedhack", "speedhacking", "speedhacker",
    "godmode", "godmoding", "noclip", "noclipping", "exploiting", "exploiter", "teamkilling", "teamkiller", "team killing",
    "team killer", "betraying", "betrayer", "griefing", "griefer",
];
/// The tools of cheating, as someone has or uses them.
const TOOL: &[&str] = &[
    "aimbot", "aimbots", "wallhack", "wallhacks", "hack", "hacks", "hax", "cheat", "cheats", "cheat engine", "esp",
    "mod menu", "modmenu", "trainer", "triggerbot", "spinbot", "speedhack", "speedhacks", "godmode", "noclip",
];
/// Someone who cheats, unnamed: "there's a hacker on red".
const CHEATER: &[&str] = &[
    "hacker", "hackers", "cheater", "cheaters", "aimbotter", "aimbotters", "wallhacker", "exploiter", "teamkiller",
    "team killer", "griefer", "haxor", "spinbotter", "speedhacker",
];
/// Saying someone is (doing) it.
const LINK: &[&str] = &[
    "is still", "are still", "was still", "has been", "have been", "had been", "is", "are", "was", "were", "keeps",
    "keep", "kept", "been", "be", "is just", "is always", "is literally",
];
/// Saying someone uses a tool.
const USING: &[&str] = &["is using", "are using", "was using", "uses", "using", "has", "have", "got", "is running", "runs", "running", "with"];
/// Making it stronger.
const STRONGER: &[&str] = &[
    "so", "totally", "clearly", "obviously", "definitely", "def", "deffo", "literally", "actually", "blatantly",
    "openly", "still", "always", "just", "really", "prob", "probably", "lowkey", "straight", "straight up", "also",
    "like", "100%", "fully", "100",
];
/// a, an, the, such a: before a cheat's word.
const CHEAT_ARTICLE: &[&str] = &["such a", "a", "an", "the", "some", "such", "one", "another", "a few", "multiple", "two"];
/// Saying there's someone: "there's a hacker".
const THERE_IS: &[&str] = &["there's", "theres", "there is", "there are", "there be", "we have", "we got", "we've got", "they have", "they got", "got"];
/// Words that ask how or why: a question about the feature, never a request.
const QUESTION: &[&str] = &["how", "why", "what", "when", "where", "who", "whats", "what's", "hows"];

/// The line as it's read: compatibility forms folded (NFKC), lower case, straight apostrophes, no control characters,
/// one space between words, [`LONGEST`] characters at most.
pub fn normalise(text: &str) -> String {
    let folded: String = text
        .nfkc()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' | '`' | '\u{00B4}' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .filter(|c| !matches!(*c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}'))
        .take(LONGEST)
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A clause's words: each word with what clings to it taken off (`@admin,` is `admin`), and `,` or `:` after a word as
/// a word of its own (an address: "admin, ban zed").
fn words(clause: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in clause.split_whitespace() {
        let ends_with_mark = raw.ends_with(',') || raw.ends_with(':');
        let word: String = raw
            .trim_matches(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '%'))
            .trim_matches('\'')
            .to_owned();
        if !word.is_empty() {
            out.push(word);
        }
        if ends_with_mark {
            out.push(",".to_owned());
        }
    }
    out
}

/// The clauses of a line: split at `.`, `!`, `?`, `;` and the word "but", each trimmed of spaces, commas and colons.
fn clauses(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in line.split(['.', '!', '?', ';']) {
        let mut current: Vec<&str> = Vec::new();
        for word in part.split_whitespace() {
            if word.trim_matches(|c: char| !c.is_alphanumeric()) == "but" {
                out.push(current.join(" "));
                current.clear();
            } else {
                current.push(word);
            }
        }
        out.push(current.join(" "));
    }
    out.into_iter()
        .map(|c| c.trim_matches(|ch: char| ch.is_whitespace() || ch == ',' || ch == ':').to_owned())
        .filter(|c| !c.is_empty())
        .collect()
}

/// Whether a clause denies: a negating word, a `n't`, or a phrase saying nothing's needed.
fn denies(words: &[String]) -> bool {
    const NO: &[&str] = &[
        "not", "no", "never", "nobody", "none", "nothing", "dont", "doesnt", "isnt", "wasnt", "arent", "werent", "cant",
        "cannot", "wont", "shouldnt", "didnt", "wouldnt", "couldnt", "aint", "nvm", "nevermind", "neither", "nor",
    ];
    words.iter().any(|w| NO.contains(&w.as_str()) || w.ends_with("n't")) || {
        let text = words.join(" ");
        text.contains("never mind") || text.contains("no need") || text.contains("all good now")
    }
}

/// `phrases` is a list of words, some of several: the longest that `words` starts with at `at`, and how many words it
/// took.
fn starts(words: &[String], at: usize, phrases: &[&str]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for phrase in phrases {
        let parts: Vec<&str> = phrase.split(' ').collect();
        if at + parts.len() <= words.len() && parts.iter().enumerate().all(|(i, p)| words[at + i] == *p) && best.is_none_or(|b| parts.len() > b) {
            best = Some(parts.len());
        }
    }
    best
}

fn is(word: Option<&String>, list: &[&str]) -> bool {
    word.is_some_and(|w| list.contains(&w.as_str()))
}

/// Words with the commas taken out.
fn plain(words: &[String]) -> Vec<String> {
    words.iter().filter(|w| w.as_str() != ",").cloned().collect()
}

/// Skips every word of `list` from `at` on.
fn skip(words: &[String], mut at: usize, list: &[&str]) -> usize {
    while let Some(n) = starts(words, at, list) {
        at += n;
    }
    at
}

/// The whole clause is a call for staff: a staff word with a greeting, an article, a please or a presence word about
/// it ("mods please", "admins around", "any mods online"); someone needing or looking for staff ("we need an admin
/// here", "looking for a moderator"); a question whether staff are on ("are there any admins on", "is an admin on",
/// "where are the mods").
fn staff_call(words: &[String]) -> bool {
    let w = plain(words);
    let n = w.len();
    if n == 0 {
        return false;
    }
    let tail_ok = |from: usize| skip(&w, from, &[POLITE, PRESENT, &["here", "now", "asap", "pls", "please", "too"]].concat()) == n;
    // [greeting] [article] staff [please] [present] [please]
    let at = skip(&w, 0, GREET);
    let at = skip(&w, at, ARTICLE);
    if is(w.get(at), STAFF) && tail_ok(at + 1) {
        return true;
    }
    // [i | we] need | want [article] staff …
    let at = skip(&w, 0, GREET);
    let at = starts(&w, at, &["i", "we", "i'd", "we'd", "i'll", "we'll", "id"]).map_or(at, |k| at + k);
    if let Some(k) = starts(&w, at, &["need", "needs", "want", "wanna", "require", "request", "would like", "need like"]) {
        let at = skip(&w, at + k, ARTICLE);
        if is(w.get(at), STAFF) && tail_ok(at + 1) {
            return true;
        }
    }
    // [i'm | we're] looking | searching | waiting | calling for [article] staff …
    let at = skip(&w, 0, GREET);
    let at = starts(&w, at, &["i'm", "im", "i am", "we're", "were", "we are", "i've been", "ive been", "been"]).map_or(at, |k| at + k);
    if let Some(k) = starts(&w, at, &["looking for", "searching for", "waiting for", "calling for", "calling", "asking for"]) {
        let at = skip(&w, at + k, &["all", "the", "an", "a", "any", "some"]);
        if is(w.get(at), STAFF) && tail_ok(at + 1) {
            return true;
        }
    }
    // is | are [there] [article] staff [present] …; where is | are [the] staff
    let at = skip(&w, 0, GREET);
    if let Some(k) = starts(&w, at, &["is there", "are there", "is", "are", "where is", "where are", "where's", "wheres", "anyone"]) {
        let at = skip(&w, at + k, ARTICLE);
        if is(w.get(at), STAFF) && tail_ok(at + 1) {
            return true;
        }
    }
    false
}

/// The whole clause asks for help (no staff named): someone needing it ("need some help over here"), a bare plea
/// ("help pls", "help us"), or asking whether someone can ("could anyone help us").
fn help_call(words: &[String]) -> bool {
    let w = plain(words);
    let n = w.len();
    let tail = |from: usize| skip(&w, from, &["me", "us", "our team", "my team", "here", "over here", "pls", "please", "plz", "now", "asap", "quick", "someone", "somebody", "anyone"]) == n;
    let at = skip(&w, 0, GREET);
    let at2 = starts(&w, at, &["i", "we", "i'd", "we'd"]).map_or(at, |k| at + k);
    if let Some(k) = starts(&w, at2, &["need", "needs", "could use", "want"]) {
        let at = skip(&w, at2 + k, &["some", "a little", "a bit of", "any"]);
        if starts(&w, at, &["help", "assistance"]).is_some() && tail(at + 1) {
            return true;
        }
    }
    let at3 = starts(&w, at, &["someone", "somebody", "anyone", "anybody", "pls", "please", "plz"]).map_or(at, |k| at + k);
    if starts(&w, at3, &["help", "halp"]).is_some() && tail(at3 + 1) {
        return true;
    }
    if let Some(k) = starts(&w, at, &["can", "could", "will", "would"]) {
        let at = at + k;
        if let Some(k) = starts(&w, at, &["anyone", "someone", "somebody", "anybody", "you", "a mod", "an admin", "a moderator", "staff", "the staff"]) {
            let at = at + k;
            if starts(&w, at, &["help"]).is_some() && tail(at + 1) {
                return true;
            }
        }
    }
    false
}

/// What's left of a target: its words up to a reason or a please, a leading article dropped. `None` when it's no person
/// (the feature, a verb, nobody); `Some(None)` for someone unnamed ("him").
fn target_of(words: &[String]) -> Option<Option<String>> {
    let w = plain(words);
    let mut end = w.len();
    for (i, word) in w.iter().enumerate() {
        if i > 0 && TARGET_ENDS.contains(&word.as_str()) {
            end = i;
            break;
        }
    }
    let mut kept: Vec<String> = w[..end].to_vec();
    if kept.is_empty() {
        return None;
    }
    let text = kept.join(" ");
    if UNNAMED.iter().any(|u| text == *u) {
        return Some(None);
    }
    if matches!(kept.first().map(String::as_str), Some("the" | "that" | "this")) && kept.len() > 1 {
        let rest = kept[1..].join(" ");
        if UNNAMED.iter().any(|u| format!("{} {rest}", kept[0]) == *u) {
            return Some(None);
        }
        kept.remove(0);
    }
    let first = kept.first().map(String::as_str).unwrap_or("");
    if NOT_A_PERSON.contains(&first) || LINKING.contains(&first) || QUESTION.contains(&first) || CHEAT.contains(&first) {
        return None;
    }
    let text = kept.join(" ");
    let cut: String = text.chars().take(LONGEST_TARGET).collect();
    Some(Some(cut.trim().to_owned()))
}

/// A request to remove someone: [an address] [a please] kick | ban | mute | votekick <who> [why] ("admin, ban zed
/// please", "could someone mute zed because he's spamming", "votekick zed"); or <who> should | needs to be kicked |
/// banned | muted ("zed should be muted").
fn request(words: &[String]) -> Option<(Option<String>, &'static str)> {
    let w = words;
    // An address: a greeting, staff named (with a comma or colon after them, or straight before the verb)
    let mut at = skip(w, 0, GREET);
    at = skip(w, at, &[","]);
    if is(w.get(at), STAFF) {
        at += 1;
        at = skip(w, at, &[","]);
    }
    at = skip(w, at, &["please", "pls", "plz", "can you", "could you", "can someone", "could someone", "can somebody", "could somebody", "someone", "somebody", "can anyone", "could anyone", "can a mod", "can an admin", "could a mod", "could an admin", "can the admins", "can the mods", "can you guys", "can u", "pls just", "just", "go"]);
    at = skip(w, at, &[","]);
    let verb = if starts(w, at, &["vote kick"]).is_some() {
        at += 2;
        Some("kick")
    } else {
        w.get(at).and_then(|v| REMOVE.iter().find(|(word, _)| v == word)).map(|(_, verb)| {
            at += 1;
            *verb
        })
    };
    if let Some(verb) = verb {
        if let Some(target) = target_of(&w[at..]) {
            return Some((target, verb));
        }
        return None;
    }
    // <who> should | needs to | has to | must be | get kicked | banned | muted; <who> needs a kick | ban | mute
    let p = plain(w);
    for i in 1..p.len() {
        let Some(k) = starts(&p, i, &["should be", "should get", "needs to be", "needs to get", "need to be", "has to be", "must be", "ought to be", "gotta be", "deserves to be", "should", "needs"]) else { continue };
        let after = i + k;
        let removed = p.get(after).and_then(|v| REMOVED.iter().find(|(word, _)| v == word)).map(|(_, verb)| *verb);
        let needs_a = if removed.is_none() {
            let a = skip(&p, after, &["a", "an", "to get", "to be"]);
            p.get(a).and_then(|v| REMOVE.iter().find(|(word, _)| v == word)).map(|(_, verb)| *verb).filter(|_| a + 1 == p.len() || skip(&p, a + 1, POLITE) == p.len())
        } else {
            None
        };
        let Some(verb) = removed.or(needs_a) else { continue };
        let subject = subject_of(&p[..i])?;
        return Some((subject, verb));
    }
    None
}

/// Whom a report is about: the words before its verb, fillers at its front dropped, [`LONGEST_TARGET`] characters at
/// most. `None` when it's the speaker or nobody a report can be about; `Some(None)` for someone unnamed.
fn subject_of(words: &[String]) -> Option<Option<String>> {
    let at = skip(words, 0, FILLER);
    let kept = &words[at..];
    if kept.is_empty() {
        return None;
    }
    let text = kept.join(" ");
    if matches!(text.as_str(), "i" | "we" | "me" | "us" | "i'm" | "im") || QUESTION.contains(&kept[0].as_str()) || LINKING.contains(&kept[0].as_str()) {
        return None;
    }
    if text == "you" || text == "u" || UNNAMED.contains(&text.as_str()) {
        return Some(None);
    }
    // "this map", "the game": a thing, not a person
    let thing = if matches!(kept[0].as_str(), "the" | "this" | "that") { kept.get(1) } else { kept.first() };
    if thing.is_some_and(|w| NOT_A_PERSON.contains(&w.as_str())) || kept[0] == "if" {
        return None;
    }
    if text.chars().count() > LONGEST_TARGET {
        return None;
    }
    Some(Some(text))
}

/// A report: <who> is | keeps | has been [so…] [a] hacking | a cheater ("zed keeps hacking", "zed is such a
/// cheater"); <who> is using | has [an] aimbot ("zed is using an aimbot"); there's [a] hacker ("there's a hacker on
/// red": nobody named).
fn report(words: &[String]) -> Option<Option<String>> {
    let w = plain(words);
    // Someone's "'s": zed's hacking
    let mut w2: Vec<String> = Vec::with_capacity(w.len() + 1);
    for word in &w {
        match word.strip_suffix("'s") {
            Some(name) if !name.is_empty() && !matches!(name, "there" | "that" | "it" | "what" | "who" | "he" | "she") => {
                w2.push(name.to_owned());
                w2.push("is".to_owned());
            }
            _ => w2.push(word.clone()),
        }
    }
    let w = w2;
    // there's a hacker
    let at = skip(&w, 0, FILLER);
    if let Some(k) = starts(&w, at, THERE_IS) {
        let at = skip(&w, at + k, &["like", "a", "an", "some", "another", "one", "a few", "two", "multiple", "definitely", "def", "prob", "probably", "totally", "literally"]);
        if starts(&w, at, CHEATER).is_some() {
            return Some(None);
        }
    }
    for i in 1..w.len() {
        // <who> is | keeps [stronger] [a] cheat
        if let Some(k) = starts(&w, i, LINK) {
            let mut at = skip(&w, i + k, STRONGER);
            at = skip(&w, at, CHEAT_ARTICLE);
            at = skip(&w, at, STRONGER);
            if starts(&w, at, CHEAT).is_some() {
                return subject_of(&w[..i]);
            }
        }
        // <who> is using | has [a] tool
        if let Some(k) = starts(&w, i, USING) {
            let mut at = skip(&w, i + k, STRONGER);
            at = skip(&w, at, CHEAT_ARTICLE);
            // The tool near the clause's end ("zed has hacks on red"), so "halo has cheats you can turn on" is nothing
            if let Some(t) = starts(&w, at, TOOL)
                && w.len() <= at + t + 2
            {
                return subject_of(&w[..i]);
            }
        }
    }
    None
}

/// What a line of chat says, by its shape: `None` for anything else (most lines).
pub fn hear(text: &str) -> Option<Heard> {
    let line = normalise(text);
    if line.is_empty() {
        return None;
    }
    let mut call = false;
    let mut help = false;
    for clause in clauses(&line) {
        let words = words(&clause);
        if words.is_empty() || denies(&words) {
            continue;
        }
        if let Some((target, verb)) = request(&words) {
            return Some(Heard::Accuses { target, how: Accusing::Remove(verb) });
        }
        if let Some(target) = report(&words) {
            return Some(Heard::Accuses { target, how: Accusing::Cheats });
        }
        call |= staff_call(&words);
        help |= help_call(&words);
    }
    if call {
        Some(Heard::Call { help: false })
    } else if help {
        Some(Heard::Call { help: true })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(text: &str) -> bool {
        hear(text) == Some(Heard::Call { help: false })
    }

    fn help(text: &str) -> bool {
        hear(text) == Some(Heard::Call { help: true })
    }

    fn accused(text: &str) -> Option<(Option<String>, Accusing)> {
        match hear(text) {
            Some(Heard::Accuses { target, how }) => Some((target, how)),
            _ => None,
        }
    }

    fn named(text: &str) -> Option<String> {
        accused(text).and_then(|(target, _)| target)
    }

    #[test]
    fn a_player_calling_for_staff_is_heard_by_the_sentences_shape() {
        for text in [
            "admin", "mods please", "hey admin pls", "ADMIN!!!", "@admin", "admins around?", "mods online?", "any admins on?",
            "are there any mods online", "is an admin on", "is there a moderator here", "where are the mods",
            "we need an admin here", "i need a mod", "need admin asap", "we're looking for a moderator", "calling all admins",
            "yo mods", "an admin please", "Admin? anyone?", "is a mod on", "Mods, please.",
        ] {
            assert!(call(text), "{text}: {:?}", hear(text));
        }
    }

    #[test]
    fn asking_for_help_is_a_call_for_help_and_a_staff_call_beats_it() {
        for text in ["help pls", "need some help over here", "we need help", "could anyone help us", "help us please", "someone help", "can someone help me"] {
            assert!(help(text), "{text}: {:?}", hear(text));
        }
        assert!(call("help pls. admin?"), "staff called somewhere in the line: a call for staff");
    }

    #[test]
    fn talk_about_mods_cheats_votes_or_help_in_the_game_is_nothing() {
        for text in [
            "this mod pack rules", "nice mod pack", "cheat codes on this map lol", "how do I votekick", "how do you kick someone",
            "help me grab the flag", "the kick button is broken", "kick is bugged", "kick vote is broken lol", "gg",
            "anyone want to play swat after", "who's the admin of this server", "is this map modded", "i love this mod",
            "ban hammer lol", "mute your mic pls", "we need a sniper", "this map is cheating", "halo has cheats you can turn on",
            "kick off is in 5", "mute all", "the mods on this server are great", "can i be a mod",
            "is the mod pack on the workshop", "nice shot", "i was hacking at the wall with my sword", "lag is hacking my aim",
        ] {
            assert_eq!(hear(text), None, "{text}");
        }
    }

    #[test]
    fn a_denial_drops_its_clause_bluntly() {
        for text in ["zed isn't hacking", "don't ban zed", "zed is not cheating", "no need for an admin", "never mind admin", "pls kick zed he is not moving", "i don't need a mod", "nvm admin"] {
            assert_eq!(hear(text), None, "{text}");
        }
        // Only the clause that denies: the next one stands
        assert_eq!(named("zed isn't hacking. bravo is hacking"), Some("bravo".into()));
    }

    #[test]
    fn a_request_to_remove_someone_names_them_and_how() {
        assert_eq!(accused("admin, ban zed please"), Some((Some("zed".into()), Accusing::Remove("ban"))));
        assert_eq!(accused("could someone mute zed because he's spamming"), Some((Some("zed".into()), Accusing::Remove("mute"))));
        assert_eq!(accused("votekick zed"), Some((Some("zed".into()), Accusing::Remove("kick"))));
        assert_eq!(accused("vote kick Big Zed now"), Some((Some("big zed".into()), Accusing::Remove("kick"))));
        assert_eq!(accused("kick zed for team killing"), Some((Some("zed".into()), Accusing::Remove("kick"))));
        assert_eq!(accused("zed should be muted"), Some((Some("zed".into()), Accusing::Remove("mute"))));
        assert_eq!(accused("zed needs to be banned"), Some((Some("zed".into()), Accusing::Remove("ban"))));
        assert_eq!(accused("mods: kick the sniper guy"), Some((Some("sniper guy".into()), Accusing::Remove("kick"))));
        assert_eq!(accused("pls kick him"), Some((None, Accusing::Remove("kick"))), "him: a finding naming nobody");
        assert_eq!(accused("ban this guy"), Some((None, Accusing::Remove("ban"))));
    }

    #[test]
    fn a_report_of_cheating_names_whom_the_sentence_is_about() {
        assert_eq!(accused("zed keeps hacking"), Some((Some("zed".into()), Accusing::Cheats)));
        assert_eq!(named("zed has been wallhacking"), Some("zed".into()));
        assert_eq!(named("zed is using an aimbot"), Some("zed".into()));
        assert_eq!(named("zed is such a cheater"), Some("zed".into()));
        assert_eq!(named("zed's hacking"), Some("zed".into()));
        assert_eq!(named("zed is so obviously aimbotting"), Some("zed".into()));
        assert_eq!(named("omg zed is hacking"), Some("zed".into()), "a filler at the front isn't part of them");
        assert_eq!(named("Big Zed has hacks"), Some("big zed".into()));
        assert_eq!(named("zed keeps team killing"), Some("zed".into()));
        assert_eq!(accused("there's a hacker on red"), Some((None, Accusing::Cheats)), "nobody named");
        assert_eq!(accused("we got a cheater"), Some((None, Accusing::Cheats)));
        assert_eq!(accused("he is hacking"), Some((None, Accusing::Cheats)), "a pronoun names nobody");
        assert_eq!(hear("i was cheating lol"), None, "the speaker of themselves");
        assert_eq!(hear("is zed hacking"), None, "a question isn't a report");
    }

    #[test]
    fn a_request_or_a_report_wins_over_a_call_in_the_same_line() {
        assert_eq!(accused("admin? zed is hacking"), Some((Some("zed".into()), Accusing::Cheats)));
        assert_eq!(accused("mods pls. kick zed"), Some((Some("zed".into()), Accusing::Remove("kick"))));
    }

    #[test]
    fn a_line_is_read_folded_and_a_long_one_is_cut() {
        assert_eq!(normalise("  ＡＤＭＩＮ\u{200B}  pls\n"), "admin pls");
        assert_eq!(normalise("zed\u{2019}s hacking"), "zed's hacking");
        assert!(normalise(&"a ".repeat(1000)).chars().count() <= LONGEST);
        assert_eq!(named(&format!("{} is hacking", "z".repeat(100))), None, "a name longer than any is no report");
    }
}
