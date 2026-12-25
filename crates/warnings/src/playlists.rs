//! What a server plays, read and never changed (D30, P29; the ONI RCON package's D26): its playlist file and the
//! character mods its `dedicated.toml` names, checked for what would stop them working. Behaviour from ONI RCON's
//! spec, `design/oni-rcon/05` ("Playlist file", "Flood Infection map warning", "CHARACTER MODS"); the facts are
//! 0.10.12's own, checked on 3 December 2026 with its `dedicated check` (`design/health-and-stats.md`):
//!
//! - **A playlist that won't load**: not there, not JSON ("EOF while parsing a list at line 2 column 0"), a version
//!   other than 2 ("playlist version 3 (want 2)"), no games ("a playlist has 1 to 1024 games"), or a key the program
//!   refuses ("unknown field `zzz`, expected one of `version`, `name`, `vote_seconds`, `players`,
//!   `recommended_players`, `games`"; a game's: "game 1: unknown field `zzz`, expected one of `map`, `game` …").
//!   Each is the server not ready to start (exit 1).
//! - **Its number of games**: two were taken without a word, but with no vote ("2 game(s)" where four said "4 game(s),
//!   voted on for 15 s"; the program's own playlist page: "at least three … players vote on three of its games").
//!   0.10.13 on, a ballot's size is `vote_choices` (the playlist's own, else the server's block's or `[defaults]`': 0
//!   for no vote, or 2 to 7; three unless set), with `vote_veto` for None of the above. On 0.10.15 (`dedicated check`,
//!   23 December 2026): two games are voted on with `vote_choices` 2 or 5 but not 3 (or unset); three games with 3 or
//!   5; one game, or `vote_choices` 0, never. A ballot's size past 7 is refused ("'vote_choices' must be 0 (no vote) or
//!   2 through 7, not 8").
//! - **Flood Infection without `050_floodvoi.map`**: a game whose type is Flood Infection (or Halo 4's Flood) on a
//!   server whose game folder has Halo 3 (`halo3/halo3.dll`) but not `halo3/maps/050_floodvoi.map`: `dedicated
//!   init` leaves it out and `dedicated check` doesn't ask for it (credit: rcburke92's server manager). Unverified on
//!   0.10.12: this computer's game folder has the map, and Flood Infection on Narrows played.
//! - **A character mod named but not there**: each `customization` name with no folder of that name in the content
//!   folder's `Mods` (holding a `customization.json`) and no characters pack of that name in
//!   `Mods/Downloaded/packs/characters`. 0.10.12 refuses to start it: "no customization mod named "…" is installed:
//!   there is none in …\Mods, and no characters pack in …\Mods\Downloaded\packs\characters". How it matches a name
//!   (a folder's, or the name inside `customization.json`) wasn't seen (no character mod on this computer): both are
//!   taken, so it never warns of one that is there.
//!
//! **Guarded (D31)**: [`READER`] knows 0.10.12's and 0.10.15's keys (0.10.13 added the playlist's `vote_choices` and
//! `vote_veto`, a game's `customization` and `required_customization`, and took up to 8,192 games). On a server it covers, a key it doesn't know is the program's
//! refusal (the playlist won't load); on a newer one it's [`Plays::unexpected`] instead (the reader needs an update),
//! never a guess either way.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use surfaces::{Fields, Reader, Unexpected, Version};

use crate::checks::{About, Finding};

/// The playlist reader.
pub static READER: Reader = Reader {
    id: "playlists",
    name: "playlist reader",
    reads: "each server's playlist file, and the character mods its dedicated.toml names",
    verified: &[Version::new(0, 10, 12), Version::new(0, 10, 15)],
};

/// A playlist's own keys, as 0.10.12's and 0.10.15's refusals list them.
pub const TOP: Fields = Fields {
    place: "a playlist",
    known: &["version", "name", "vote_seconds", "vote_choices", "vote_veto", "players", "recommended_players", "games"],
};
/// A multiplayer game's keys in a playlist (one with `map` or `game`), as 0.10.12's and 0.10.15's refusals list them.
pub const GAME: Fields = Fields {
    place: "a game in a playlist",
    known: &[
        "map", "game", "name", "weight", "players", "recommended_players", "teams", "options", "rules", "world",
        "anti_cheat", "voice_team_only", "auto_teams", "base_map", "preview_image", "start_rule", "start_wait_seconds",
        "start_at_limit", "spawn_hold_seconds", "halo3", "objective_look", "customization", "required_customization",
    ],
};
/// The most games a playlist takes (0.10.15: "a playlist has 1 to 8192 games"; 0.10.12 took 1,024).
pub const MOST_GAMES: usize = 8192;
/// A ballot's size when nothing sets `vote_choices`: three, the only one before 0.10.13.
pub const VOTE_CHOICES: u64 = 3;
/// The Flood map, in a game folder.
pub const FLOOD_MAP: &str = "050_floodvoi.map";
/// The biggest playlist file read: anything bigger isn't one.
pub const LARGEST: u64 = 4 * 1024 * 1024;

/// What a server plays from, as its `dedicated.toml` says it: what the checks look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plays {
    /// Its dedicated.toml.
    pub config: PathBuf,
    /// Its playlist, as the file names it (its block's `playlist`, else `[defaults]`'), when it has one.
    pub playlist: Option<String>,
    /// Its server folder: a playlist's path is from there.
    pub folder: PathBuf,
    /// Its game folder.
    pub game: PathBuf,
    /// Its content folder.
    pub content: PathBuf,
    /// The character mods it names (`customization`: its block's, else `[defaults]`').
    pub characters: Vec<String>,
    /// Its ballot's size, as its `dedicated.toml` says it (`vote_choices`: its block's, else `[defaults]`'; 0.10.13 on).
    pub vote_choices: Option<u64>,
}

/// One game of a playlist, as far as the checks read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    /// Its map.
    pub map: String,
    /// Its game type.
    pub game: String,
}

/// A playlist file, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playlist {
    /// Its name.
    pub name: String,
    /// Its games.
    pub games: Vec<Game>,
    /// Its own ballot's size (`vote_choices`, 0.10.13 on), over the server's.
    pub vote_choices: Option<u64>,
}

/// Why a playlist won't load, in the program's own sense (each one `dedicated check` refuses).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WontLoad {
    /// Not there.
    Missing,
    /// There, but it couldn't be read (or it's too big to be one).
    Unreadable(String),
    /// Not JSON.
    NotJson(String),
    /// Not a JSON object, or its games not a list of objects.
    Shape(String),
    /// A version other than 2.
    Version(String),
    /// No games, or more than [`MOST_GAMES`].
    Games(usize),
    /// A key the program refuses, and where.
    Key(Unexpected),
}

impl WontLoad {
    /// In words, after "it won't load: ".
    pub fn words(&self) -> String {
        match self {
            WontLoad::Missing => "the file isn't there".into(),
            WontLoad::Unreadable(why) => format!("the file couldn't be read ({why})"),
            WontLoad::NotJson(why) => format!("it isn't JSON ({why})"),
            WontLoad::Shape(what) => what.clone(),
            WontLoad::Version(said) => format!("its version is {said}, and the program takes version 2"),
            WontLoad::Games(0) => "it has no games".into(),
            WontLoad::Games(count) => format!("it has {count} games, and the program takes at most {MOST_GAMES}"),
            WontLoad::Key(what) => format!("{what}, which the program refuses"),
        }
    }
}

/// Reads a playlist's text: the playlist, or why it won't load; and what its reader met that it doesn't know (only
/// when `covered` is false: on a version the reader covers, a key it doesn't know is the program's refusal).
pub fn read(text: &str, covered: bool) -> (Result<Playlist, WontLoad>, Vec<Unexpected>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => return (Err(WontLoad::NotJson(error.to_string())), Vec::new()),
    };
    let Value::Object(top) = value else { return (Err(WontLoad::Shape("it isn't a JSON object".into())), Vec::new()) };
    let mut unknown = TOP.check(top.keys().map(String::as_str));
    match top.get("version") {
        None => {}
        Some(version) if version.as_u64() == Some(2) => {}
        Some(other) => return (Err(WontLoad::Version(other.to_string())), Vec::new()),
    }
    let entries = match top.get("games") {
        Some(Value::Array(entries)) => entries,
        _ => return (Err(WontLoad::Shape("its games aren't a list".into())), Vec::new()),
    };
    if entries.is_empty() || entries.len() > MOST_GAMES {
        return (Err(WontLoad::Games(entries.len())), Vec::new());
    }
    let mut games = Vec::new();
    for (number, entry) in entries.iter().enumerate() {
        let Value::Object(entry) = entry else {
            return (Err(WontLoad::Shape(format!("its game {} isn't a JSON object", number + 1))), Vec::new());
        };
        if is_multiplayer(entry) {
            let place = format!("game {} of a playlist", number + 1);
            unknown.extend(entry.keys().filter(|key| !GAME.known.contains(&key.as_str())).map(|key| Unexpected::field(&place, key)));
        }
        let word = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
        games.push(Game { map: word("map"), game: word("game") });
    }
    if covered && let Some(first) = unknown.first() {
        return (Err(WontLoad::Key(first.clone())), Vec::new());
    }
    let name = top.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let vote_choices = top.get("vote_choices").and_then(Value::as_u64);
    (Ok(Playlist { name, games, vote_choices }), if covered { Vec::new() } else { unknown })
}

/// A multiplayer game (a map and a game type); a co-op one (`campaign`, `odst`) has keys of its own this reader
/// wasn't checked on, so it judges none of them.
fn is_multiplayer(entry: &Map<String, Value>) -> bool {
    (entry.contains_key("map") || entry.contains_key("game")) && !entry.contains_key("campaign") && !entry.contains_key("odst")
}

/// Whether a game type is Flood: "Flood Infection" (any case; a space, `-`, `_` or nothing between), or Halo 4's
/// Flood ("h4 flood"). "Floodgate Slayer" or plain "Infection" isn't.
pub fn is_flood(game: &str) -> bool {
    let lower = game.trim().to_lowercase();
    let after = |word: &str, rest: &str| -> bool {
        lower.strip_prefix(word).is_some_and(|after| {
            let after = after.strip_prefix([' ', '-', '_']).unwrap_or(after);
            after == rest
        })
    };
    after("flood", "infection") || after("h4", "flood")
}

/// What a server's plays find, read from its files now (the playlist, its game folder, its content folder), and what
/// the playlist reader met that it doesn't know. `covered`: the server runs a version [`READER`] covers (or one not
/// known yet).
pub fn check(plays: &Plays, covered: bool) -> (Vec<Finding>, Vec<Unexpected>) {
    let mut found = Vec::new();
    let mut unexpected = Vec::new();
    let file = || About::File(plays.config.clone());
    if let Some(named) = plays.playlist.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        let path = plays.folder.join(named);
        let about = About::File(path.clone());
        let (read, met) = match read_file(&path) {
            Ok(text) => read(&text, covered),
            Err(wont) => (Err(wont), Vec::new()),
        };
        unexpected = met;
        match read {
            Err(why) => found.push(
                Finding::new("playlist-wont-load").field("playlist", named.to_string()).field("why", why.words()).about(about),
            ),
            Ok(playlist) => {
                if let Some(ballot) = no_vote(playlist.games.len(), playlist.vote_choices.or(plays.vote_choices)) {
                    found.push(
                        Finding::new("playlist-few-games")
                            .field("playlist", named.to_string())
                            .field("games", playlist.games.len().to_string())
                            .field("ballot", ballot)
                            .about(about.clone()),
                    );
                }
                let halo3 = plays.game.join("halo3");
                let flood: Vec<&Game> = playlist.games.iter().filter(|game| is_flood(&game.game)).collect();
                if !flood.is_empty() && halo3.join("halo3.dll").is_file() && !halo3.join("maps").join(FLOOD_MAP).is_file() {
                    let games: Vec<String> = flood.iter().map(|g| if g.map.is_empty() { g.game.clone() } else { format!("{} on {}", g.game, g.map) }).collect();
                    found.push(
                        Finding::new("flood-map-missing")
                            .field("playlist", named.to_string())
                            .field("games", games.join(", "))
                            .field("maps", halo3.join("maps").display().to_string())
                            .about(about),
                    );
                }
            }
        }
    }
    for name in &plays.characters {
        if !character_there(&plays.content, name) {
            found.push(
                Finding::new("character-mod-missing")
                    .key(name.to_lowercase())
                    .field("name", name.clone())
                    .field("mods", plays.content.join("Mods").display().to_string())
                    .about(file()),
            );
        }
    }
    (found, unexpected)
}

/// Why a playlist of `games` games has no vote before each match with a ballot of `choices` (none set: three), in
/// words after "its playlist has N game(s): "; `None` when it has one, or none was asked for (`vote_choices = 0`).
/// As 0.10.15's `dedicated check` said it (23 December 2026): a ballot of three needs three games; any other size
/// takes two or more.
pub fn no_vote(games: usize, choices: Option<u64>) -> Option<String> {
    match choices.unwrap_or(VOTE_CHOICES) {
        0 => None,
        VOTE_CHOICES if games < 3 => Some(
            "players vote on three of a playlist's games before each match (its vote_choices, 3 unless set), so with fewer \
             there's no vote"
                .into(),
        ),
        _ if games < 2 => Some("a vote takes two games or more, so there's no vote".into()),
        _ => None,
    }
}

fn read_file(path: &Path) -> Result<String, WontLoad> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(WontLoad::Missing),
        Err(error) => return Err(WontLoad::Unreadable(error.to_string())),
    };
    let mut bytes = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|error| WontLoad::Unreadable(error.to_string()))?;
    if bytes.len() as u64 > LARGEST {
        return Err(WontLoad::Unreadable(format!("it's over {} MB", LARGEST / 1024 / 1024)));
    }
    String::from_utf8(bytes).map_err(|_| WontLoad::NotJson("it isn't UTF-8 text".into()))
}

/// Whether a character mod of this name is in the content folder: a folder of its name (any case) in `Mods` holding
/// a `customization.json`, a `customization.json` there naming it, or a characters pack of its name.
pub fn character_there(content: &Path, name: &str) -> bool {
    let wanted = name.trim().to_lowercase();
    let mods = content.join("Mods");
    let named = |dir: &Path| -> bool {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
            entry.file_name().to_string_lossy().to_lowercase() == wanted && entry.path().is_dir()
        })
    };
    if named(&mods.join("Downloaded").join("packs").join("characters")) {
        return true;
    }
    std::fs::read_dir(&mods).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        let manifest = path.join("customization.json");
        if !manifest.is_file() {
            return false;
        }
        if entry.file_name().to_string_lossy().to_lowercase() == wanted {
            return true;
        }
        std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
            .and_then(|value| value.get("name").and_then(Value::as_str).map(|n| n.trim().to_lowercase()))
            .is_some_and(|n| n == wanted)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_reads_as_0_10_12_takes_it_and_each_refusal_is_its_own() {
        let (got, met) = read(r#"{ "version": 2, "name": "E8 probe", "vote_seconds": 15, "games": [
            { "map": "Guardian", "game": "Team Slayer", "weight": 2, "start_rule": "everyone" },
            { "map": "Narrows", "game": "Flood Infection" } ] }"#, true);
        let playlist = got.unwrap();
        assert_eq!((playlist.name.as_str(), playlist.games.len()), ("E8 probe", 2));
        assert!(met.is_empty());
        let refused = |text: &str| read(text, true).0.unwrap_err().words();
        assert_eq!(refused(r#"{ "version": 3, "games": [ {"map": "Guardian", "game": "Slayer"} ] }"#), "its version is 3, and the program takes version 2");
        assert_eq!(refused(r#"{ "version": 2, "name": "None", "games": [ ] }"#), "it has no games");
        assert!(refused(r#"{ "version": 2, "games": [ {"map": "Guardian"} "#).starts_with("it isn't JSON"));
        assert_eq!(refused(r#"{ "version": 2, "zzz": 1, "games": [ {"map": "Guardian", "game": "Slayer"} ] }"#), "a field it doesn't know (zzz in a playlist), which the program refuses");
        assert_eq!(
            refused(r#"{ "games": [ {"map": "Guardian", "game": "Slayer", "zzz": 2} ] }"#),
            "a field it doesn't know (zzz in game 1 of a playlist), which the program refuses"
        );
        // A co-op game's keys weren't checked here: never judged
        assert!(read(r#"{ "games": [ {"campaign": {"mission": 1}, "difficulty": "x"} ] }"#, true).0.is_ok());
        // On a newer program a key it doesn't know is the reader's to learn, not a refusal
        let (got, met) = read(r#"{ "version": 2, "games": [ {"map": "Guardian", "game": "Slayer", "zzz": 2} ] }"#, false);
        assert!(got.is_ok());
        assert_eq!(met, vec![Unexpected::field("game 1 of a playlist", "zzz")]);
    }

    #[test]
    fn a_playlist_reads_as_0_10_15_takes_it_with_its_ballots_size() {
        // As 0.10.15 ran it on 23 December 2026 (a hidden test server; the name made up)
        let (got, met) = read(r#"{"version": 2, "name": "Night ballot", "vote_seconds": 20, "vote_choices": 5, "vote_veto": true,
            "games": [{"map": "Guardian", "game": "Slayer", "required_customization": [], "customization": []},
                      {"map": "Valhalla", "game": "Slayer"}]}"#, true);
        assert!(met.is_empty());
        assert_eq!(got.unwrap().vote_choices, Some(5));
        // 0.10.15's dedicated check: two games voted on with 2 or 5, not 3 or unset; three with 3 or 5; one, or 0, never
        for (games, choices, vote) in
            [(2, Some(2), true), (2, Some(5), true), (2, Some(3), false), (2, None, false), (3, Some(3), true), (3, Some(5), true), (3, None, true), (1, Some(5), false)]
        {
            assert_eq!(no_vote(games, choices).is_none(), vote, "{games} games, vote_choices {choices:?}");
        }
        assert_eq!(no_vote(1, Some(0)), None, "no vote asked for: nothing to say");
        let many = format!(r#"{{"games": [{}]}}"#, vec![r#"{"map": "Guardian", "game": "Slayer"}"#; 8193].join(","));
        assert_eq!(read(&many, true).0.unwrap_err(), WontLoad::Games(8193));
    }

    #[test]
    fn flood_is_flood_infection_or_halo_4s_flood_and_nothing_like_it() {
        for (game, flood) in [
            ("Flood Infection", true),
            ("flood-infection", true),
            ("FLOOD_INFECTION", true),
            ("floodinfection", true),
            ("H4 Flood", true),
            ("Infection", false),
            ("Floodgate Slayer", false),
            ("Flood Infection Classic", false),
        ] {
            assert_eq!(is_flood(game), flood, "{game}");
        }
    }
}
