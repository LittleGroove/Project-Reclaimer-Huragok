// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! Who's who in Huragok, and the New Mombasa look every page, log line and message shares.
//!
//! Huragok is named for the Engineer of Halo 3: ODST. During the Battle of Mombasa a Huragok called Quick to Adjust
//! found New Mombasa's city AI, the Superintendent, dying in its data centre beneath the city. It repaired it, then
//! took in everything it held, the Superintendent's subroutine Vergil included, and carried it out of the city. In
//! this program the three are its parts:
//!
//! ```text
//!   HURAGOK         the Engineer: the program itself, and what it builds and mends
//!                   (installing, updating, the GUI, the database)
//!   SUPERINTENDENT  the city AI that kept New Mombasa running: it keeps every server
//!                   up, starts, stops, restarts and counts down, and its watchdog
//!                   notices a server in trouble
//!   VERGIL          the subroutine Dr. Endesha wrote to watch over his daughter Sadie:
//!                   it watches over the players (automod, in-game commands, bans, mutes)
//! ```
//!
//! Each has a four-letter tag on every log line, the way the Rookie's HUD labelled the Engineer "VRGL", and a colour.
//! Its face heads every page and shows how the servers are doing, with the eight expressions it had in the game
//! ([`FACES`]).
//!
//! The Rookie never met the Superintendent face to face. It reached him through what the city ran: a payphone
//! terminal that rang until he answered ("SUPERINTENDENT ONLINE"), street signs that lit up SLOW DOWN, KEEP RIGHT and
//! DETOUR to steer him, doors that stayed shut for the police and opened for the ODSTs ("WELCOME! ACCESS GRANTED!"),
//! and its public-address speakers, where Vergil answered in the city's stock phrases. Players here meet it the same
//! way: every line Huragok sends them is one of those phrases ([`NOTICES`]), then, in plain words, what happened, why,
//! and what comes next ([`CALLOUTS`] says which phrase heads which line).
//!
//! Ported from the Python version's `lore.py`, the idea behind all of it (D9).
//!
//! Who made Huragok, whose ideas it took and its licence are in [`credits`] (E10), with Microsoft's notice for the
//! game's words quoted here; the licence texts of the crates by other people it's built from, which it carries, in
//! [`licences`].

#![warn(missing_docs)]

pub mod credits;
pub mod licences;

/// A colour, by what it means. The VISR ones mark what a line is about; the parts' own mark who speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    /// Friendly: running, healthy, done (VISR: allies).
    Green,
    /// Hostile: crashed, FAULTED, errors (VISR: enemies).
    Red,
    /// Look here: a warning, something to check (VISR: beacons and terminals).
    Yellow,
    /// Starting up; players joining and leaving, chat, moderation.
    Cyan,
    /// Restarts and countdowns.
    Magenta,
    /// Huragok's own.
    Violet,
    /// The Superintendent's own.
    Amber,
    /// Vergil's own.
    Sky,
    /// Nothing going on: stopped, asleep.
    Gray,
}

/// What the colours mean, the way an ODST's VISR marks what it sees.
pub const VISR: [(Colour, &str); 5] = [
    (Colour::Green, "friendly: running, healthy, done (VISR: allies)"),
    (Colour::Red, "hostile: crashed, FAULTED, errors (VISR: enemies)"),
    (Colour::Yellow, "look here: a warning, something to check (VISR: beacons and terminals)"),
    (Colour::Cyan, "starting up; players joining and leaving, chat, moderation"),
    (Colour::Magenta, "restarts and countdowns"),
];

/// One of the three parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The Engineer: the program itself.
    Huragok,
    /// The city AI: the servers.
    Superintendent,
    /// The subroutine: the players.
    Vergil,
}

/// Who a part is: its name, tag, colour, what it does here, and who it was in New Mombasa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Persona {
    /// "Superintendent".
    pub name: &'static str,
    /// "SUPT": on every log line it speaks.
    pub tag: &'static str,
    /// Its own colour.
    pub colour: Colour,
    /// What it does here, in a few words.
    pub does: &'static str,
    /// Who it was in New Mombasa, and what it is here.
    pub story: &'static str,
}

impl Part {
    /// The three, in the order the help lists them.
    pub const ALL: [Part; 3] = [Part::Superintendent, Part::Vergil, Part::Huragok];

    /// Who this part is.
    pub const fn persona(self) -> &'static Persona {
        match self {
            Part::Huragok => &HURAGOK,
            Part::Superintendent => &SUPERINTENDENT,
            Part::Vergil => &VERGIL,
        }
    }

    /// The part a four-letter tag names.
    pub fn from_tag(tag: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|part| part.persona().tag == tag)
    }
}

const HURAGOK: Persona = Persona {
    name: "Huragok",
    tag: "HRGK",
    colour: Colour::Violet,
    does: "builds and mends: installing, updating, the GUI, the database",
    story: "the Engineer, Quick to Adjust: it mended the dying city AI and carried it out of the city. Here it builds \
            and mends: installing, updating, the GUI and the database",
};
const SUPERINTENDENT: Persona = Persona {
    name: "Superintendent",
    tag: "SUPT",
    colour: Colour::Amber,
    does: "keeps the servers running: starts, stops, restarts, the watchdog",
    story: "New Mombasa's city AI, which kept the lights, trains and signs running. Here it keeps every server up: \
            starts, stops, restarts, countdowns, and the watchdog that notices a server in trouble",
};
const VERGIL: Persona = Persona {
    name: "Vergil",
    tag: "VRGL",
    colour: Colour::Sky,
    does: "watches over the players: automod, in-game commands, bans, mutes",
    story: "the subroutine Dr. Endesha wrote to watch over his daughter Sadie, through the city's cameras and \
            microphones. Here it watches over the players: automod, in-game commands, bans, mutes, their records",
};

/// The part behind a log line, by the Rust module it came from (`superintendent::server`, `vergil::automod`): the
/// code's crates are the parts. The servers and their consoles are the Superintendent's (the state machine, the
/// console client, and the pieces it plugs into: the process backend, the log reader, the watchdog), the players are
/// Vergil's, everything else is Huragok's. Matched by whole crate names, never by letters.
pub fn speaker(target: &str) -> Part {
    let first = target.split("::").next().unwrap_or(target);
    match first {
        "superintendent" | "rcon" | "process" | "serverlog" | "watchdog" => Part::Superintendent,
        "vergil" => Part::Vergil,
        _ => Part::Huragok,
    }
}

/// A page of the GUI. Each belongs to a part, and is titled with it (what the console's keys were, D9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// Every server, and each server's own page.
    Servers,
    /// Who's on, who's been on, and each player's record.
    Players,
    /// Bans, ranks, word rules, banned names, interval messages.
    Moderation,
    /// The bot.
    Discord,
    /// Huragok itself: updates, starting by itself, folders, export.
    Huragok,
}

impl Page {
    /// Every page, in the order they're shown.
    pub const ALL: [Page; 5] = [Page::Servers, Page::Players, Page::Moderation, Page::Discord, Page::Huragok];

    /// The part a page belongs to.
    pub const fn part(self) -> Part {
        match self {
            Page::Servers => Part::Superintendent,
            Page::Players | Page::Moderation => Part::Vergil,
            Page::Discord | Page::Huragok => Part::Huragok,
        }
    }
}

/// A line the Superintendent posted or said, and where it's from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    /// The short name the code uses for it.
    pub key: &'static str,
    /// Its words, exactly as it posted or said them.
    pub text: &'static str,
    /// Where it's from.
    pub source: &'static str,
}

const CAMPAIGN: &str = "New Mombasa's signs and posters: Bungie's \"KEEP IT CLEAN\" campaign of 2008, the manual, the \
                        \"Keep It Clean\" trailer";

/// The Superintendent's own words, as it posted or said them. **Never paraphrase one, and never make one up:** the
/// tests pin them, and a new one comes from the game or Bungie's campaign, with where it's from. The level lines
/// survive in the game's files only in lowercase, so their capitals and stops are Halopedia's.
pub const NOTICES: [Notice; 29] = [
    Notice { key: "clean", text: "KEEP IT CLEAN!", source: CAMPAIGN },
    Notice { key: "calm", text: "PLEASE REMAIN CALM!", source: CAMPAIGN },
    Notice { key: "emergency", text: "METROPOLITAN EMERGENCY!", source: CAMPAIGN },
    Notice { key: "detour", text: "DETOUR! PROCEED WITH CAUTION!", source: CAMPAIGN },
    Notice { key: "hero", text: "BE A HERO! REPORT VIOLATORS!", source: CAMPAIGN },
    Notice { key: "dust", text: "PARDON OUR DUST!", source: CAMPAIGN },
    Notice { key: "taxes", text: "YOUR TAX DOLLARS AT WORK!", source: CAMPAIGN },
    Notice { key: "limits", text: "OBEY POSTED LIMITS!", source: CAMPAIGN },
    Notice { key: "uphill", text: "YIELD TO UPHILL TRAFFIC!", source: CAMPAIGN },
    Notice { key: "fire", text: "IN CASE OF FIRE, USE STAIRS", source: CAMPAIGN },
    Notice { key: "school", text: "SCHOOL ZONE. PLEASE SLOW DOWN.", source: "Tayari Plaza, at the dead Brutes and Elites" },
    Notice { key: "bill", text: "FINAL NOTICE. BILL PAST DUE.", source: "Tayari Plaza" },
    Notice {
        key: "property",
        text: "KEEP IT CLEAN! RESPECT PUBLIC PROPERTY!",
        source: "ONI Alpha Site: the officer wants a door opened",
    },
    Notice {
        key: "toll",
        text: "BRIDGE TOLL ACCEPTED. HAVE A PLEASANT TRIP.",
        source: "ONI Alpha Site, once the bridge charges blow",
    },
    Notice { key: "construction", text: "CONSTRUCTION AHEAD! EXPECT DELAYS!", source: "Data Hive, from here on" },
    Notice { key: "welcome", text: "WELCOME! ACCESS GRANTED!", source: "the data stacks, opening for the Rookie alone" },
    Notice { key: "hitchhikers", text: "WARNING! HITCHHIKERS MAY BE ESCAPED CONVICTS!", source: "Data Hive, to the officer" },
    Notice { key: "crime scene", text: "CRIME SCENE! RESTRICTED ENTRY!", source: "Data Hive" },
    Notice { key: "caution", text: "CAUTION! TRAVELLER! CAUTION!", source: "Data Hive" },
    Notice { key: "crime", text: "CRIME DOESN'T PAY!", source: "Data Hive, as the corrupt officer dies" },
    Notice { key: "citizens", text: "GOOD CITIZENS DO THEIR PART!", source: "Data Hive, right after it" },
    Notice { key: "hello", text: "HELLO, TRAVELLER. MOMBASA WELCOMES YOU!", source: "Sadie's Story, log 1" },
    Notice { key: "stressed", text: "ANXIOUS? STRESSED? PLEASE REMAIN CALM.", source: "Sadie's Story, log 1" },
    Notice { key: "emergency stop", text: "EMERGENCY STOP. PLEASE REMAIN CALM.", source: "Sadie's Story, log 1, from the train" },
    Notice { key: "speed", text: "WATCH YOUR SPEED! CHILDREN AT PLAY!", source: "Sadie's Story, log 2" },
    Notice { key: "parking", text: "NO PARKING! VIOLATORS WILL BE TICKETED AND TOWED!", source: "Sadie's Story, log 3" },
    Notice {
        key: "come again",
        text: "TRANSACTION COMPLETE! PLEASE COME AGAIN!",
        source: "Sadie's Story, log 11, from a cash machine",
    },
    Notice { key: "recycling", text: "RECYCLING! DO YOUR PART!", source: "Sadie's Story, log 16" },
    Notice { key: "last train", text: "ALL ABOARD! LAST TRAIN NOW DEPARTING!", source: "Sadie's Story, log 30" },
];

/// The words of the notice with this key; `None` for a key that isn't one.
pub fn notice_text(key: &str) -> Option<&'static str> {
    NOTICES.iter().find(|notice| notice.key == key).map(|notice| notice.text)
}

/// How it signed its messages.
pub const SIGN_OFF: &str = "Keep it clean!";

/// The ODSTs' motto.
pub const MOTTO: &str = "Feet first into hell.";

/// The name, as the Rookie's HUD would draw it.
pub const BANNER: [&str; 4] = [
    r" _  _  _   _  ___     _      ___   ___   _  __",
    r"| || || | | || _ \   /_\    / __| / _ \ | |/ /",
    r"| __ || |_| ||   /  / _ \  | (_ || (_) || ' <",
    r"|_||_| \___/ |_|_\ /_/ \_\  \___| \___/ |_|\_\ ",
];

/// Its eight expressions, as it showed them on New Mombasa's screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// `[^_^]`
    Happy,
    /// `[o_o]`
    Neutral,
    /// `[-_-]`
    Bored,
    /// `[o_O]`
    Confused,
    /// `[;_;]`
    Sad,
    /// `[>_<]`
    Angry,
    /// `[-.-]`
    Sleeping,
    /// `[   ]`: not answering.
    Off,
}

/// Every face.
pub const FACES: [Face; 8] =
    [Face::Happy, Face::Neutral, Face::Bored, Face::Confused, Face::Sad, Face::Angry, Face::Sleeping, Face::Off];

impl Face {
    /// How it looks. Every face is the same width, so they line up.
    pub const fn glyph(self) -> &'static str {
        match self {
            Face::Happy => "[^_^]",
            Face::Neutral => "[o_o]",
            Face::Bored => "[-_-]",
            Face::Confused => "[o_O]",
            Face::Sad => "[;_;]",
            Face::Angry => "[>_<]",
            Face::Sleeping => "[-.-]",
            Face::Off => "[   ]",
        }
    }
}

/// How it heads each line Huragok sends players: (the situation, its face, which of its words, `""` for none). The
/// rest of the line says plainly what happened, why, and what comes next; changing a face or a notice here changes
/// it everywhere. Automod's harden with what Vergil did: a mute, then a kick or a ban.
pub const CALLOUTS: [(&str, Face, &str); 27] = [
    // The Superintendent: the servers
    ("countdown", Face::Confused, "calm"),  // [o_O] PLEASE REMAIN CALM! Server restarting in 5 minutes: daily restart.
    ("now", Face::Sleeping, "dust"),        // [-.-] PARDON OUR DUST! Server is restarting now: join again in a minute…
    ("after game", Face::Neutral, "construction"), // [o_o] CONSTRUCTION AHEAD! EXPECT DELAYS! This server restarts after…
    ("cancelled", Face::Happy, ""),         // [^_^] The server restart has been cancelled. Keep it clean!
    ("mod update", Face::Happy, "taxes"),   // [^_^] YOUR TAX DOLLARS AT WORK! A new version of HugeGrass is out: this…
    ("release out", Face::Neutral, "dust"), // [o_o] PARDON OUR DUST! Project Reclaimer 0.10.9 is out. This server…
    ("self update", Face::Sleeping, "dust"), // [-.-] PARDON OUR DUST! This server is updating to Project Reclaimer…
    // Vergil: the players
    ("mute", Face::Confused, "clean"),      // [o_O] KEEP IT CLEAN! That isn't allowed here (rude, strike 1): muted …
    ("kick", Face::Angry, "crime"),         // [>_<] CRIME DOESN'T PAY! That isn't allowed here (slurs, strike 2 …
    ("ban", Face::Angry, "crime"),          // [>_<] CRIME DOESN'T PAY! … (threats, strike 1): banned for good.
    ("name", Face::Confused, "clean"),      // [o_O] KEEP IT CLEAN! Change your name, it isn't allowed here …
    ("still muted", Face::Bored, "clean"),  // [-_-] KEEP IT CLEAN! You're still muted (rude): 2 days 23 hours left.
    ("caught", Face::Happy, "taxes"),       // to everyone: [^_^] YOUR TAX DOLLARS AT WORK! Vergil caught Bravo (…).
    ("warn", Face::Neutral, "limits"),      // [o_o] OBEY POSTED LIMITS! Warning from Alice: spawn killing.
    ("immune", Face::Happy, "hero"),        // [^_^] BE A HERO! REPORT VIOLATORS! Charlie is a member here: …
    ("voice off", Face::Sleeping, "calm"),  // [-.-] PLEASE REMAIN CALM! Alice turned global voice (V) off for 10 …
    ("voice on", Face::Happy, "taxes"),     // [^_^] YOUR TAX DOLLARS AT WORK! Global voice (V) is back on after …
    ("promoted", Face::Happy, "welcome"),   // [^_^] WELCOME! ACCESS GRANTED! Alice made you a moderator here.
    ("no votes", Face::Bored, "limits"),    // [-_-] OBEY POSTED LIMITS! Alice took Bravo's votes away for 10 minutes…
    ("votes back", Face::Happy, "citizens"), // [^_^] GOOD CITIZENS DO THEIR PART! Alice gave your votes back: …
    ("respawn", Face::Neutral, "detour"),   // [o_o] DETOUR! PROCEED WITH CAUTION! Bravo respawned on Red team: stuck.
    ("sided", Face::Neutral, "detour"),     // [o_o] DETOUR! PROCEED WITH CAUTION! You're on Red, the side you chose: …
    ("request", Face::Neutral, "hero"),     // to staff: [o_o] BE A HERO! REPORT VIOLATORS! Nate (probationary …) asks…
    ("request confirmed", Face::Happy, "taxes"), // [^_^] YOUR TAX DOLLARS AT WORK! Mod confirmed your request #3, …
    ("request denied", Face::Neutral, ""),  // [o_o] Mod turned down your request #3, !kick Bravo: not enough.
    // Huragok's Discord bot: linking
    ("link code", Face::Happy, "citizens"), // [^_^] GOOD CITIZENS DO THEIR PART! Your link code is K7P-42Q: in the …
    ("linked", Face::Happy, "welcome"),     // [^_^] WELCOME! ACCESS GRANTED! You're linked to Buck on Discord: …
];

fn callout_entry(situation: &str) -> Option<(Face, &'static str)> {
    CALLOUTS
        .iter()
        .find(|(name, _, _)| *name == situation)
        .map(|&(_, face, words)| (face, words))
}

/// How it heads what players read in `situation` (one of [`CALLOUTS`]): its face and its words, `"[o_O] KEEP IT
/// CLEAN!"`. `None` for a situation that isn't one.
pub fn notice(situation: &str) -> Option<String> {
    let (face, words) = callout_entry(situation)?;
    let words = if words.is_empty() { "" } else { notice_text(words)? };
    Some(if words.is_empty() { face.glyph().to_string() } else { format!("{} {words}", face.glyph()) })
}

/// What players read: its face and its words, then what happened and why in plain words. `None` for a situation that
/// isn't one of [`CALLOUTS`].
pub fn callout(situation: &str, text: &str) -> Option<String> {
    Some(format!("{} {text}", notice(situation)?))
}

/// Where a server is in its life, as far as the Superintendent's face cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Stopped.
    Idle,
    /// Being started.
    Launch,
    /// Getting ready to start.
    Preparing,
    /// Started, not answering yet.
    Booting,
    /// Up.
    Running,
    /// Started some other way: watched, never stopped.
    External,
    /// Counting down to a restart.
    Countdown,
    /// Stopping.
    Stopping,
    /// Restarting.
    Restarting,
    /// Crashed, waiting to try again.
    Backoff,
    /// Stopped trying after starts that kept failing.
    Faulted,
}

/// What the face looks at for one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRow {
    /// Its name.
    pub name: String,
    /// Its phase.
    pub phase: Phase,
    /// Its status, as the Servers page shows it ("RESTART IN 4m (daily restart)").
    pub status: String,
    /// Players on it now.
    pub players: u32,
    /// Its settings have a mistake it can't start with.
    pub config_error: bool,
}

/// The Superintendent's mood: a face, maybe one of its notices, and what's going on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mood {
    /// Its face.
    pub face: Face,
    /// One of [`NOTICES`]' texts, or `""`.
    pub notice: &'static str,
    /// What's going on, in plain words.
    pub summary: String,
    /// The colour of the line.
    pub colour: Colour,
}

impl Mood {
    /// `[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 2 of 2 servers up, 14 players on`
    pub fn line(&self) -> String {
        let mut bits = vec![format!("{} SUPERINTENDENT", self.face.glyph())];
        if !self.notice.is_empty() {
            bits.push(self.notice.to_string());
        }
        if !self.summary.is_empty() {
            bits.push(self.summary.clone());
        }
        bits.join(" · ")
    }
}

fn named(rows: &[&ServerRow], what: &str) -> String {
    let first = rows[0];
    let more = if rows.len() > 1 { format!(" (and {} more)", rows.len() - 1) } else { String::new() };
    let what = if what.is_empty() { first.status.to_lowercase() } else { what.to_string() };
    format!("{} {what}{more}", first.name)
}

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

fn text(key: &str) -> &'static str {
    notice_text(key).expect("a notice the lore names")
}

/// The mood's words with no servers at all (`huragok report` says a data folder named with `--data` otherwise).
pub const NO_SERVERS_YET: &str = "no servers yet: add one on the Servers page";

/// The Superintendent's face for the servers as the Servers page has them: the worst thing going on wins.
/// `answering` is false when the GUI can't reach the running Huragok.
pub fn mood(rows: &[ServerRow], answering: bool) -> Mood {
    if !answering {
        return Mood { face: Face::Off, notice: "", summary: "Huragok isn't answering".into(), colour: Colour::Gray };
    }
    if rows.is_empty() {
        return Mood {
            face: Face::Confused,
            notice: text("dust"),
            summary: NO_SERVERS_YET.into(),
            colour: Colour::Yellow,
        };
    }
    let phase = |names: &[Phase]| -> Vec<&ServerRow> { rows.iter().filter(|r| names.contains(&r.phase)).collect() };

    let faulted = phase(&[Phase::Faulted]);
    if !faulted.is_empty() {
        let summary = named(&faulted, "is FAULTED");
        return Mood { face: Face::Angry, notice: text("emergency"), summary, colour: Colour::Red };
    }
    // A mistake in its settings (its program missing, say) is as grave, but it isn't FAULTED: a server running on with
    // one was said to be (the switch's rehearsal, 2026-12-23), the words the console's alerts give it instead
    let mistaken: Vec<&ServerRow> = rows.iter().filter(|r| r.config_error).collect();
    if !mistaken.is_empty() {
        let summary = named(&mistaken, "has a mistake in its settings");
        return Mood { face: Face::Angry, notice: text("emergency"), summary, colour: Colour::Red };
    }
    let crashed = phase(&[Phase::Backoff]);
    if !crashed.is_empty() {
        let summary = named(&crashed, "crashed; trying again");
        return Mood { face: Face::Sad, notice: text("dust"), summary, colour: Colour::Red };
    }
    let busy = phase(&[Phase::Countdown, Phase::Stopping, Phase::Restarting]);
    if !busy.is_empty() {
        return Mood { face: Face::Confused, notice: text("calm"), summary: named(&busy, ""), colour: Colour::Yellow };
    }
    let starting = phase(&[Phase::Launch, Phase::Preparing, Phase::Booting]);
    if !starting.is_empty() {
        let summary = named(&starting, "is starting");
        return Mood { face: Face::Neutral, notice: text("detour"), summary, colour: Colour::Cyan };
    }
    let up = phase(&[Phase::Running, Phase::External]);
    if up.is_empty() {
        let summary = format!("every server is stopped ({})", rows.len());
        return Mood { face: Face::Sleeping, notice: "", summary, colour: Colour::Gray };
    }
    let players: u32 = up.iter().map(|r| r.players).sum();
    let summary = format!(
        "{} of {} up, {} on",
        up.len(),
        plural(rows.len(), "server"),
        plural(players as usize, "player"),
    );
    if players > 0 {
        Mood { face: Face::Happy, notice: text("clean"), summary, colour: Colour::Green }
    } else {
        Mood { face: Face::Bored, notice: text("taxes"), summary, colour: Colour::Green }
    }
}

/// (tag, name, what it does) for each part, for the help.
pub fn who_is_who() -> Vec<(&'static str, &'static str, &'static str)> {
    Part::ALL.iter().map(|part| part.persona()).map(|p| (p.tag, p.name, p.does)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn row(name: &str, phase: Phase, status: &str, players: u32) -> ServerRow {
        ServerRow { name: name.into(), phase, status: status.into(), players, config_error: false }
    }

    fn up(name: &str) -> ServerRow {
        row(name, Phase::Running, "RUNNING  up 2h 14m", 3)
    }

    #[test]
    fn each_module_speaks_as_its_part() {
        for (target, tag) in [
            ("superintendent::server", "SUPT"),
            ("superintendent", "SUPT"),
            ("rcon::client", "SUPT"),
            ("watchdog", "SUPT"),
            ("process::backend", "SUPT"),
            ("serverlog::tail", "SUPT"),
            ("huragok::service", "HRGK"),
            ("vergil::automod", "VRGL"),
            ("vergil", "VRGL"),
            ("discord::feeds", "HRGK"),
            ("gui::pages", "HRGK"),
            ("tokio_tungstenite", "HRGK"),
            ("superintendentish::x", "HRGK"), // a match is by whole crate names, not letters
        ] {
            assert_eq!(speaker(target).persona().tag, tag, "{target}");
        }
    }

    #[test]
    fn every_page_belongs_to_a_part_and_every_part_has_a_page() {
        let parts: HashSet<Part> = Page::ALL.iter().map(|page| page.part()).collect();
        assert_eq!(parts, Part::ALL.into_iter().collect());
        assert_eq!(Page::Servers.part(), Part::Superintendent);
        assert_eq!(Page::Players.part(), Part::Vergil);
    }

    #[test]
    fn tags_are_four_letters_and_name_their_part() {
        for part in Part::ALL {
            assert_eq!(part.persona().tag.len(), 4);
            assert_eq!(Part::from_tag(part.persona().tag), Some(part));
        }
        assert_eq!(Part::from_tag("NOPE"), None);
    }

    #[test]
    fn the_superintendents_face_follows_the_worst_thing_going_on() {
        let alpha = up("Alpha");
        let empty = row("Beta", Phase::Running, "RUNNING", 0);
        let stopped = row("Gamma", Phase::Idle, "stopped", 0);
        let both = mood(&[alpha.clone(), empty.clone()], true);
        assert_eq!(both.face, Face::Happy);
        assert_eq!(mood(std::slice::from_ref(&alpha), true).notice, "KEEP IT CLEAN!");
        assert_eq!(both.summary, "2 of 2 servers up, 3 players on");
        assert_eq!(mood(&[empty.clone(), stopped.clone()], true).face, Face::Bored);
        assert_eq!(mood(std::slice::from_ref(&empty), true).notice, "YOUR TAX DOLLARS AT WORK!");
        assert_eq!(mood(std::slice::from_ref(&stopped), true).face, Face::Sleeping);
        assert_eq!(mood(std::slice::from_ref(&stopped), true).notice, "");

        let starting = row("Delta", Phase::Booting, "STARTING", 0);
        assert_eq!(mood(&[alpha.clone(), starting.clone()], true).face, Face::Neutral);
        assert!(mood(std::slice::from_ref(&starting), true).summary.contains("Delta is starting"));

        let counting = row("Echo", Phase::Countdown, "RESTART IN 4m (daily restart)", 2);
        assert_eq!(mood(&[starting.clone(), counting.clone()], true).face, Face::Confused);
        assert_eq!(mood(std::slice::from_ref(&counting), true).notice, "PLEASE REMAIN CALM!");
        assert!(mood(std::slice::from_ref(&counting), true).summary.contains("Echo restart in 4m"));

        let crashed = row("Fox", Phase::Backoff, "CRASHED - retry in 5 s", 0);
        assert_eq!(mood(&[counting.clone(), crashed.clone()], true).face, Face::Sad);
        assert_eq!(mood(std::slice::from_ref(&crashed), true).notice, "PARDON OUR DUST!");

        let faulted = row("Golf", Phase::Faulted, "FAULTED", 0);
        let worst = mood(&[crashed, faulted, row("Hotel", Phase::Faulted, "FAULTED", 0)], true);
        assert_eq!(worst.face, Face::Angry);
        assert_eq!(worst.notice, "METROPOLITAN EMERGENCY!");
        assert_eq!(worst.colour, Colour::Red);
        assert_eq!(worst.summary, "Golf is FAULTED (and 1 more)");
        assert!(worst.line().starts_with("[>_<] SUPERINTENDENT · METROPOLITAN EMERGENCY! · Golf"));

        let broken = ServerRow { config_error: true, ..row("India", Phase::Idle, "CONFIG ERROR", 0) };
        assert_eq!(mood(std::slice::from_ref(&broken), true).face, Face::Angry);
        assert_eq!(mood(std::slice::from_ref(&broken), true).summary, "India has a mistake in its settings");
        // Running with one (its program gone from its folder) it's no FAULTED server; a FAULTED one is said first
        let running_broken = ServerRow { config_error: true, ..row("Juliet", Phase::Running, "RUNNING", 0) };
        let both = mood(&[running_broken.clone(), broken.clone()], true);
        assert_eq!((both.face, both.summary.as_str()), (Face::Angry, "Juliet has a mistake in its settings (and 1 more)"));
        assert_eq!(mood(&[running_broken, row("Kilo", Phase::Faulted, "FAULTED", 0)], true).summary, "Kilo is FAULTED");
        assert_eq!(mood(&[], true).face, Face::Confused);
        assert_eq!(mood(std::slice::from_ref(&alpha), false).face, Face::Off);
        assert_eq!(mood(&[alpha], true).line(), "[^_^] SUPERINTENDENT · KEEP IT CLEAN! · 1 of 1 server up, 3 players on");
    }

    #[test]
    fn the_notices_are_the_superintendents_own() {
        // Word for word as it posted them (Bungie's 2008 "KEEP IT CLEAN" campaign, the manual, the trailer) or said
        // them in the game (the levels' speakers, Sadie's Story's subtitles): never paraphrase one, never make one up.
        let texts: HashSet<&str> = NOTICES.iter().map(|notice| notice.text).collect();
        let expected: HashSet<&str> = [
            "KEEP IT CLEAN!", "PLEASE REMAIN CALM!", "METROPOLITAN EMERGENCY!", "DETOUR! PROCEED WITH CAUTION!",
            "BE A HERO! REPORT VIOLATORS!", "PARDON OUR DUST!", "YOUR TAX DOLLARS AT WORK!", "OBEY POSTED LIMITS!",
            "YIELD TO UPHILL TRAFFIC!", "IN CASE OF FIRE, USE STAIRS",
            "SCHOOL ZONE. PLEASE SLOW DOWN.", "FINAL NOTICE. BILL PAST DUE.", "KEEP IT CLEAN! RESPECT PUBLIC PROPERTY!",
            "BRIDGE TOLL ACCEPTED. HAVE A PLEASANT TRIP.", "CONSTRUCTION AHEAD! EXPECT DELAYS!",
            "WELCOME! ACCESS GRANTED!", "WARNING! HITCHHIKERS MAY BE ESCAPED CONVICTS!",
            "CRIME SCENE! RESTRICTED ENTRY!", "CAUTION! TRAVELLER! CAUTION!", "CRIME DOESN'T PAY!",
            "GOOD CITIZENS DO THEIR PART!", "HELLO, TRAVELLER. MOMBASA WELCOMES YOU!",
            "ANXIOUS? STRESSED? PLEASE REMAIN CALM.", "EMERGENCY STOP. PLEASE REMAIN CALM.",
            "WATCH YOUR SPEED! CHILDREN AT PLAY!", "NO PARKING! VIOLATORS WILL BE TICKETED AND TOWED!",
            "TRANSACTION COMPLETE! PLEASE COME AGAIN!", "RECYCLING! DO YOUR PART!",
            "ALL ABOARD! LAST TRAIN NOW DEPARTING!",
        ]
        .into_iter()
        .collect();
        assert_eq!(texts, expected);
        let keys: HashSet<&str> = NOTICES.iter().map(|notice| notice.key).collect();
        assert_eq!(keys.len(), NOTICES.len(), "every notice has its own key");
        assert!(NOTICES.iter().all(|notice| !notice.source.is_empty()), "every notice says where it's from");
    }

    #[test]
    fn the_faces_are_eight_and_line_up() {
        assert_eq!(FACES.len(), 8);
        let widths: HashSet<usize> = FACES.iter().map(|face| face.glyph().len()).collect();
        assert_eq!(widths.len(), 1);
    }

    #[test]
    fn every_line_players_read_starts_with_its_face_and_its_words() {
        for (situation, face, words) in CALLOUTS.iter() {
            assert_ne!(*face, Face::Off, "{situation}");
            assert!(words.is_empty() || notice_text(words).is_some(), "{situation}: {words}");
        }
        let situations: HashSet<&str> = CALLOUTS.iter().map(|(name, _, _)| *name).collect();
        assert_eq!(situations.len(), CALLOUTS.len(), "each situation once");
        assert_eq!(
            callout("ban", "That isn't allowed here (threats, strike 1): banned for good.").unwrap(),
            "[>_<] CRIME DOESN'T PAY! That isn't allowed here (threats, strike 1): banned for good."
        );
        assert_eq!(notice("mute").unwrap(), "[o_O] KEEP IT CLEAN!");
        assert_eq!(notice("caught").unwrap(), "[^_^] YOUR TAX DOLLARS AT WORK!");
        assert_eq!(notice("linked").unwrap(), "[^_^] WELCOME! ACCESS GRANTED!");
        assert_eq!(
            callout("cancelled", "The server restart has been cancelled. Keep it clean!").unwrap(),
            "[^_^] The server restart has been cancelled. Keep it clean!" // a face, and no notice
        );
        assert_eq!(notice("no such situation"), None);
    }

    #[test]
    fn the_help_names_every_part() {
        let who = who_is_who();
        assert_eq!(who.len(), 3);
        assert!(who.contains(&("SUPT", "Superintendent", "keeps the servers running: starts, stops, restarts, the watchdog")));
        assert!(BANNER.iter().all(|line| !line.is_empty()));
        assert_eq!(MOTTO, "Feet first into hell.");
        assert_eq!(SIGN_OFF, "Keep it clean!");
    }
}
