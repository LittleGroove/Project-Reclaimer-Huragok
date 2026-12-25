//! The catalogue: every warning Huragok can raise about a server, as data (the Python version's
//! `templates/warnings.toml`). Each rule has an id, a kind, the area it's about, its words with `{fields}` the checker
//! fills in, what to do about it, the newest Project Reclaimer version it was checked on, and where it shows.
//!
//! Huragok warns and carries on: a warning never stops a server, and it's never a guess dressed up as a refusal (a
//! guess may be wrong after a Project Reclaimer update). Only what's in Rust's scope is here (D12, B3-B6): what the
//! Python version said about what a server plays from its own reading of playlists, maps and layouts, about SteamCMD
//! and the Workshop it managed, and about docker, is left out; `PORTED.md` says each one's fate. D30 (3 December
//! 2026) brought back a few read-only checks of what a server plays ([`crate::playlists`]): a playlist that won't
//! load, its number of games, Flood Infection without its map, a character mod named but not there.

use surfaces::{Reader, Version};

/// What kind of warning, in the order they're shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The server's own program said no (a reload refused).
    Refused,
    /// What the server said while it played (a game skipped, its game crashing again and again).
    Seen,
    /// Huragok's own judgement of something the server lets through, or of its setup (no console, no game files).
    Check,
    /// Nothing wrong, worth knowing.
    Info,
}

impl Kind {
    /// Every kind, in the order they're shown.
    pub const ALL: [Kind; 4] = [Kind::Refused, Kind::Seen, Kind::Check, Kind::Info];

    /// Its word, as the window and `huragok check` start a line with it (the Python version's `WORDS`).
    pub const fn word(self) -> &'static str {
        match self {
            Kind::Refused => "Refused",
            Kind::Seen => "Seen",
            Kind::Check => "Check",
            Kind::Info => "Info",
        }
    }

    /// Its word as stored and sent (`refused`, `seen`, `check`, `info`): what the Discord bot reads.
    pub const fn key(self) -> &'static str {
        match self {
            Kind::Refused => "refused",
            Kind::Seen => "seen",
            Kind::Check => "check",
            Kind::Info => "info",
        }
    }

    /// How a count of them is said: `2 to check`.
    pub const fn counted(self) -> &'static str {
        match self {
            Kind::Refused => "refused",
            Kind::Seen => "seen",
            Kind::Check => "to check",
            Kind::Info => "for your information",
        }
    }

    /// Its mark, for a short line (the Python version's `MARKS`).
    pub const fn mark(self) -> &'static str {
        match self {
            Kind::Refused => "✗",
            Kind::Seen => "!",
            Kind::Check => "?",
            Kind::Info => "i",
        }
    }

    /// The kind its stored word names.
    pub fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// What a rule is about: where it's shown first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// How the server runs: its program, its console, its game files, its ban list.
    Runs,
    /// What it plays.
    Plays,
    /// Its program's updates.
    Updates,
    /// Huragok's own doing.
    Huragok,
}

/// Where a rule's warnings show. Every one shows on the window's Servers page; `huragok check` shows what's about a
/// server's setup (never what it said while it played); Discord's staff alerts only what the host must act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shows {
    /// On the window's Servers page, on the server's row and in its details.
    pub window: bool,
    /// In `huragok check`.
    pub check: bool,
    /// As an alert in the Discord staff channel (`warning.raised` with `discord`).
    pub discord: bool,
}

/// About its setup: the window and `check`.
const SETUP: Shows = Shows { window: true, check: true, discord: false };
/// About its setup, and the host must act: Discord too.
const SETUP_ALERT: Shows = Shows { window: true, check: true, discord: true };
/// What it said while it played: the window.
const SEEN: Shows = Shows { window: true, check: false, discord: false };
/// What it said while it played, and the host must act: Discord too.
const SEEN_ALERT: Shows = Shows { window: true, check: false, discord: true };

/// One rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// How the checkers name it.
    pub id: &'static str,
    /// Its kind.
    pub kind: Kind,
    /// What it's about.
    pub area: Area,
    /// What's wrong and why, with `{fields}`.
    pub text: &'static str,
    /// What to do about it (`""`: nothing to say).
    pub fix: &'static str,
    /// The newest Project Reclaimer version it was checked on: a server newer than every rule has [`READER`], the
    /// warning checks as one more reader, behind it, said in the readers' one line ([`READERS_BEHIND`]). Brought up to
    /// date after each release's tests.
    pub checked: &'static str,
    /// Where it shows.
    pub shows: Shows,
}

/// The warnings' own checks, as one more reader of Project Reclaimer (D31): verified on every version a rule was
/// checked on, so a server newer than every rule has them in the readers' one line ([`READERS_BEHIND`]) and on its
/// row, rather than a line of their own (decided 2 December 2026: one warning line on a Reclaimer release day).
pub static READER: Reader = Reader {
    id: "warnings",
    name: "warning checks",
    reads: "each server's setup and what it says, as every rule in the catalogue checks them",
    verified: &[Version::new(0, 10, 8), Version::new(0, 10, 9), Version::new(0, 10, 12), Version::new(0, 10, 15)],
};
/// The rule for readers of Project Reclaimer's surfaces verified only up to an older version than the server's (D31).
pub const READERS_BEHIND: &str = "readers-behind";
/// The rule for a reader that met something it doesn't know (D31), one for each reader.
pub const READER_NEEDS_UPDATE: &str = "reader-needs-update";

const fn rule(id: &'static str, kind: Kind, area: Area, text: &'static str, fix: &'static str, checked: &'static str, shows: Shows) -> Rule {
    Rule { id, kind, area, text, fix, checked, shows }
}

/// Every rule. New ones go at the end of their part.
pub const RULES: &[Rule] = &[
    // ---- How it runs: its folder as Huragok finds it (at discovery, and whenever its files change) ----------------
    rule(
        "no-console",
        Kind::Check,
        Area::Runs,
        "No console: there's no [rcon] password in its dedicated.toml. Huragok starts it and keeps it on, watching its \
         status.json, but can't tell players anything or moderate.",
        "Add password = \"...\" (something long) under [rcon] in its dedicated.toml; the server uses it from its next \
         start.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "environment",
        Kind::Info,
        Area::Runs,
        "Set where Huragok runs, and read by the program over its dedicated.toml: {overrides}.",
        "Change the file and remove the variable, or keep it on purpose.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "program-missing",
        Kind::Check,
        Area::Runs,
        "Its program ({program}) isn't in its folder, so it can't start until it's there.",
        "{how}",
        "0.10.12",
        SETUP_ALERT,
    ),
    rule(
        "firewall-blocked",
        Kind::Check,
        Area::Runs,
        "{firewall} is on and no rule lets players in to its program ({program}). {asks}",
        "{how}",
        "0.10.12",
        SETUP_ALERT,
    ),
    rule(
        "game-files-missing",
        Kind::Check,
        Area::Runs,
        "Its game folder ({game}) lacks {what}, which every server needs: it can't start without them.",
        "Point game in its dedicated.toml at a folder that has them (MCC's own folder works), or copy them in from MCC.",
        "0.10.9",
        SETUP_ALERT,
    ),
    rule(
        "content-folder-missing",
        Kind::Check,
        Area::Plays,
        "Its content folder ({content}) names a folder that isn't on this computer (a folder copied in from \
         elsewhere?): it has none of the maps, game modes or mods it had there.",
        "Point content at its folder here in its dedicated.toml.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "ban-list-missing",
        Kind::Check,
        Area::Runs,
        "Its ban list ({bans}) isn't on this computer: the server starts with none, and the bans it had where it came \
         from stayed there.",
        "Copy that bans.json here and name it in its dedicated.toml; Huragok's own bans and ranks are put on it by \
         themselves.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "steamcmd-missing",
        Kind::Check,
        Area::Updates,
        "Its [workshop] steamcmd ({steamcmd}) isn't on this computer: it can't fetch its Workshop items or their \
         updates.",
        "Point steamcmd under [workshop] in its dedicated.toml at SteamCMD on this computer.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "reach-variants-missing",
        Kind::Info,
        Area::Plays,
        "Halo: Reach's game and map variants aren't in {game} (0.10.0's dedicated init left them out), and with them \
         Reach's own game types.",
        "Copy the four *_variants folders from MCC's haloreach folder into its haloreach folder.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "crash-loop",
        Kind::Seen,
        Area::Runs,
        "Its game crashed {crashes} times in a row (its supervision.json); the program keeps starting it again.",
        "Its console says why (open it on the Servers page): a map, a mod or a game mode is the usual cause.",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "stats-relay-off",
        Kind::Info,
        Area::Huragok,
        "Huragok's stats relay is off (its stats.relay setting): this server reports its games straight to the stats \
         service, so leaderboards and the kill feed get nothing new from it.",
        "Turn it on (huragok setting stats.relay true); the server is pointed at the relay from its next start.",
        "0.10.9",
        SETUP,
    ),
    rule(
        "roles-missing",
        Kind::Check,
        Area::Updates,
        "Its program has no server roles (it answered \"Unknown command\" to role): it's older than Project Reclaimer \
         0.10.10, where every server here is meant to run 0.10.12 or later. Huragok's ranks are on its admin and \
         vote-kick immune lists instead, and faculty on its admin list, but its players see no ranks and moderators \
         have no Mod role there.",
        "Update it: set auto_update = true in its dedicated.toml (it updates as it next starts), or put the newest \
         program in its folder by hand.",
        "0.10.15",
        SETUP,
    ),
    // ---- Huragok's readers of Project Reclaimer (D31): as its console or status.json says its version, and as each
    // reader meets what it doesn't know --------------------------------------------------------------------------------
    rule(
        READERS_BEHIND,
        Kind::Info,
        Area::Huragok,
        "Huragok's {reader} {need} an update for Project Reclaimer {version}: {verified}, so what {shows} is marked \
         unverified until then.",
        "Nothing to change on the server: a newer Huragok reads it. Until then Huragok reads what it can and guesses \
         nothing.",
        "0.10.12",
        SETUP,
    ),
    rule(
        READER_NEEDS_UPDATE,
        Kind::Check,
        Area::Huragok,
        "Huragok's {reader} needs an update for Project Reclaimer {version}: it met {what}. What it shows is marked \
         unverified until then; it reads what it can and guesses nothing.",
        "{fix}",
        "0.10.12",
        SETUP,
    ),
    // ---- What it plays: what the server said while it played (its console and server.log) -------------------------
    rule(
        "plays-reload-refused",
        Kind::Refused,
        Area::Plays,
        "The server refused its changed files as it reloaded them ({why}): it keeps playing what it played before, and \
         no other change to its dedicated.toml applies until this is fixed.",
        "Put the file right: the server reloads it by itself.",
        "0.10.8",
        SETUP_ALERT,
    ),
    rule(
        "plays-game-skipped",
        Kind::Seen,
        Area::Plays,
        "{game} was skipped at {at}: its map failed to load {times} times in a row ({reason}). The server skips it for \
         {skip}.",
        "Its server.log says more. A map that keeps failing to load is often a damaged or half-installed mod map.",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "plays-game-unplayable",
        Kind::Seen,
        Area::Plays,
        "{game} can't be played ({reason}), the server said at {at}: it's skipped from now on.",
        "Its server.log says more; the game may need fewer objects or mods.",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "plays-nothing-playable",
        Kind::Seen,
        Area::Plays,
        "No game of its playlist could be played (the last: {game}), the server said at {at}: it stopped.",
        "Its server.log says why each game failed.",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "plays-game-passed-over",
        Kind::Seen,
        Area::Plays,
        "{game} ended with no results {times} times in a row with players in it, the server said at {at}: its playlist \
         goes on without it.",
        "",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "plays-game-retried",
        Kind::Seen,
        Area::Plays,
        "{game}'s map failed to load at {at} ({reason}): the server started it again ({times} time(s) in a row).",
        "",
        "0.10.9",
        SEEN,
    ),
    rule(
        "plays-game-load-failed",
        Kind::Seen,
        Area::Plays,
        "{game} couldn't be loaded at {at} ({reason}): the server started again.",
        "",
        "0.10.9",
        SEEN,
    ),
    rule(
        "plays-console-game-failed",
        Kind::Seen,
        Area::Plays,
        "{game}, a game chosen outside its playlist, couldn't be played at {at} ({reason}): the server went on with its \
         playlist.",
        "",
        "0.10.9",
        SEEN,
    ),
    // ---- Program updates: raised by the updater (B4), once it's built (`checks::releases`) -------------------------
    rule(
        "release-pinned",
        Kind::Info,
        Area::Updates,
        "Pinned to Project Reclaimer {version} by its own file (auto_update = false), so it stays there: {newest} is \
         out.",
        "Nothing to do if that's on purpose; players need the server's exact version to join. To follow releases, set \
         auto_update = true in its dedicated.toml (it counts from its next start).",
        "0.10.9",
        SETUP,
    ),
    rule(
        "release-overdue",
        Kind::Seen,
        Area::Updates,
        "Still on Project Reclaimer {version}, though {newest} came out at {out} and auto_update is on: its own update \
         didn't happen{why}.",
        "Its console says why (open it on the Servers page). A restart makes it look again as it starts; or put \
         {newest}'s program in its folder by hand ({page}).",
        "0.10.9",
        SEEN_ALERT,
    ),
    rule(
        "release-old-file",
        Kind::Check,
        Area::Updates,
        "It updated itself to Project Reclaimer {version} at {since}, but its program still runs from the old file \
         ({old}): Huragok restarts it onto the new one once nobody is on, and it hasn't been empty since.",
        "Its next update may not go in until then. Restart it when it suits, or let it empty.",
        "0.10.9",
        SETUP,
    ),
    // ---- Mod updates: raised by the updater (B4, D25) from the server's own [workshop] lines -----------------------
    rule(
        "mod-update-waiting",
        Kind::Seen,
        Area::Updates,
        "{mod}: downloaded, waiting for a restart: the map is in use, so the server can't put the new version in.",
        "Huragok restarts its game {when} (restarts.mod_update), its players told why; the new version goes in as the new game starts.",
        "0.10.9",
        SEEN,
    ),
    rule(
        "mod-update-stuck",
        Kind::Seen,
        Area::Updates,
        "{mod}: {restarts} restart(s) didn't put the new version in; the server still can't install it ({reason}).",
        "Something else may have the map open (another server on this content folder, a game on this computer, an antivirus scan): once it's closed, restart the server's game (its console's `restart`) to put the update in. A stop and start doesn't help: a cold start opens the map before the update goes in.",
        "0.10.9",
        SEEN_ALERT,
    ),
    // ---- Restarts (D41): the Superintendent's checks before it stops a running server for a restart ---------------
    rule(
        "restart-refused",
        Kind::Refused,
        Area::Runs,
        "Not restarted ({reason}): {why}. It was left running as it was, rather than stopped for a start that might fail.",
        "Put that right (in its {file}, a playlist it names, or its folder); a check that ran out of time was held up \
         by something (a slow or missing drive, an antivirus scan). Its next restart checks again. The staff heard of \
         it as the Superintendent's alert.",
        "0.10.12",
        SETUP,
    ),
    // ---- Its VPN block (P14): behaviour from ONI RCON's spec, design/oni-rcon/04 (F4 VPN list health) ------------
    rule(
        "vpn-refusing-everyone",
        Kind::Seen,
        Area::Runs,
        "Its VPN block refuses everyone but admins and players allowed through: no VPN list is loaded yet, and \
         fail_closed is on, so nobody else can join until one is.",
        "The server fetches its lists as it starts and every so often; its server.log says why it couldn't. To let \
         everyone in until a list arrives, set fail_closed = false in the [vpn] table of its {file}.",
        "0.10.12",
        SEEN_ALERT,
    ),
    rule(
        "vpn-not-blocking",
        Kind::Seen,
        Area::Runs,
        "Its VPN block is on, but blocks nobody: {why}.",
        "Its server.log says why its lists came to nothing. The server fetches them as it starts and every so often.",
        "0.10.12",
        SEEN,
    ),
    rule(
        "vpn-list-problem",
        Kind::Seen,
        Area::Runs,
        "Its VPN list {list} couldn't be fetched ({problem}): it blocks with the other lists it has ({size}).",
        "Check the list's address in the [vpn] table of its {file}; the server tries again by itself.",
        "0.10.12",
        SEEN,
    ),
    rule(
        "vpn-list-stale",
        Kind::Check,
        Area::Runs,
        "Its VPN list {list} was last fetched {age} ago ({size}): the networks it blocks may be out of date.",
        "The server refreshes its lists by itself; its server.log says why it hasn't. A list no longer kept up to date \
         can come out of the [vpn] table of its {file}.",
        "0.10.12",
        SETUP,
    ),
    // ---- What it plays: read, never changed (D30, P29; ONI RCON's spec, design/oni-rcon/05) ---------------------------
    rule(
        "playlist-wont-load",
        Kind::Check,
        Area::Plays,
        "Its playlist {playlist} won't load: {why}. The server won't start until it's put right (its dedicated check \
         says the same).",
        "Put the file right, or point playlist in its dedicated.toml at another; dedicated check in its folder says \
         whether the program takes it.",
        "0.10.15",
        SETUP,
    ),
    rule(
        "playlist-few-games",
        Kind::Info,
        Area::Plays,
        "Its playlist {playlist} has {games} game(s): {ballot}, and its games come round in turn.",
        "Add games to it if players should vote (from Project Reclaimer 0.10.13, vote_choices = 2 also gives two games a \
         vote); leave it if they're meant to come round in turn.",
        "0.10.15",
        SETUP,
    ),
    rule(
        "flood-map-missing",
        Kind::Check,
        Area::Plays,
        "Its playlist {playlist} has Flood ({games}), but 050_floodvoi.map isn't in {maps}: players can vote for it and \
         the server can't load it (dedicated init leaves that map out, and dedicated check doesn't ask for it).",
        "Copy 050_floodvoi.map from the maps folder of MCC's halo3 folder into {maps}.",
        "0.10.12",
        SETUP,
    ),
    rule(
        "character-mod-missing",
        Kind::Check,
        Area::Plays,
        "Its dedicated.toml names the character mod \"{name}\" (customization), but it isn't in {mods}, nor among the \
         characters packs downloaded there: the server won't start with it named.",
        "Put the mod's folder (with its customization.json) in {mods}, or take its name out of customization.",
        "0.10.12",
        SETUP,
    ),
    rule(
        "restore-state-off",
        Kind::Check,
        Area::Runs,
        "Restarts lose the game in progress here: restore_state is off, so the game Huragok saves before each restart \
         isn't carried on from.",
        "If its games should carry on after a restart, set restore_state = true in its [[server]] block (or [defaults]) \
         in its {file}; it applies from its next start. Leave it off if each start should begin afresh.",
        "0.10.15",
        SETUP,
    ),
    // ---- Huragok's team balance beside the server's own (decided 4 December 2026; on Discord's staff
    // alerts too, decided the same day) ----------------------------------------------------------------------------
    rule(
        "balance-twice",
        Kind::Info,
        Area::Huragok,
        "Both team balances are on: its own round balance (round_balance under [teams] in its {file}) evens its teams \
         during a round, and Huragok's team balance is switched on for it too. Huragok's stays out of a server that \
         evens its own teams, so its switch does nothing here.",
        "One of them is enough. Switch Huragok's off (the Servers page's Team balance, or huragok server set {server} \
         team_balance off), or set round_balance = false under [teams] in its {file} (Project Reclaimer marks its own \
         experimental).",
        "0.10.12",
        SETUP_ALERT,
    ),
];

/// The rule with this id.
pub fn rule_of(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

/// A version's numbers, for comparing: `0.10.9` -> `[0, 10, 9]`; betas and suffixes count only by their numbers, at
/// most four of them; `""` -> `[]` (the Python version's `version_key`).
pub fn version_key(version: &str) -> Vec<u64> {
    let mut numbers = Vec::new();
    let mut current: Option<u64> = None;
    for c in version.chars().chain(std::iter::once(' ')) {
        match c.to_digit(10) {
            Some(digit) => current = Some(current.unwrap_or(0).saturating_mul(10).saturating_add(u64::from(digit))),
            None => {
                if let Some(number) = current.take() {
                    numbers.push(number);
                }
            }
        }
    }
    numbers.truncate(4);
    numbers
}

/// The newest Project Reclaimer version any rule was checked on.
pub fn newest_checked() -> &'static str {
    RULES.iter().map(|rule| rule.checked).filter(|v| !v.is_empty()).max_by_key(|v| version_key(v)).unwrap_or("")
}

/// A rule's words with the checker's fields in: `{name}` replaced by its value; one the checker didn't give is left as
/// it is (the Python version logged it and said the words as they were).
pub fn fill(template: &str, fields: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let named = after.find('}').map(|close| &after[..close]).filter(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
        });
        match named.and_then(|name| fields.iter().find(|(key, _)| *key == name).map(|(_, value)| (name, value))) {
            Some((name, value)) => {
                out.push_str(value);
                rest = &after[name.len() + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_filled_and_one_not_given_is_left_as_it_is() {
        let fields = [("file", "big".to_string()), ("why", "game {4}".to_string())];
        assert_eq!(fill("The server refuses {file}: {why}.", &fields), "The server refuses big: game {4}.");
        assert_eq!(fill("{missing} and {file}", &fields), "{missing} and big");
        assert_eq!(fill("password = \"{\" }", &fields), "password = \"{\" }");
        assert_eq!(fill("", &fields), "");
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(version_key("0.10.10") > version_key("0.10.9"));
        assert!(version_key("0.10.9") > version_key("0.9.23"));
        assert_eq!(version_key("v0.10.12-beta.1"), [0, 10, 12, 1]);
        assert_eq!(version_key(""), Vec::<u64>::new());
    }
}
