//! The stats in Discord (the second half), over `crates/stats`: `/stats` (a player's service record), `/leaderboard`
//! (any stat, over any period, one server's, map's or mode's, a past season's), the boards `[leaderboards]` lists,
//! each one message kept in its channel, Red against Blue, each finished game's Carnage Report, and a season begun or
//! over. The Python version's `standings.py` and `statscommands.py`.
//!
//! - **Games and seasons are followed from their tables** (`games`, `seasons`), as the ledger is: nothing of the past
//!   is posted when the bot starts, and a restart misses nothing.
//! - **A game's post carries its files (D21)**: the kill feed as a text file (no more button that sends it to whoever
//!   presses it), each kill with the medals it earned (`00:41 Alpha > Bravo · Spartan Laser · Double Kill, Laser Kill`:
//!   decided 4 December 2026), and, when the server kept one, its theater film. What doesn't fit in a post here is named in it and
//!   left out. Only the post's channel and message are kept (`discord_posts` `game:<id>`), never an attachment's
//!   address (they expire).
//! - **A name Vergil wouldn't let in a game is never shown** on a board: "(name hidden)".

use serde_json::{Value, json};
use stats::boards::{self, Board, Period, Reading};

use crate::bot::{Bot, Cx};
use crate::card::Card;
use crate::clean::clean;
use crate::model::Interaction;
use crate::rest::File;
use crate::store;
use crate::texts::{heading, say};

/// A name that can't be shown.
pub const HIDDEN: &str = "(name hidden)";
/// A card's text, under Discord's 4,096.
const MOST_TEXT: usize = 4000;
/// A Carnage Report's rare medals named; the rest counted.
const MOST_MEDALS: usize = 10;
/// Leaders named on a season's card; the rest counted.
const MOST_TIED: usize = 5;
/// The board that's Red against Blue.
pub const RED_BLUE: &str = "red-blue";
/// A kept board's key in `discord_posts` (`board:` is the status board's).
const BOARD_KEY: &str = "leaderboard:";
/// The boards are brought up to date no more often than this.
const FLOOR_MINUTES: f64 = 5.0;
/// Games followed at once.
const GAMES_AT_ONCE: i64 = 20;
/// The medals a Carnage Report names, unless `feed.games.rare_medals` says.
pub const RARE_MEDALS: &[&str] = &[
    "killtacular", "killtrocity", "killimanjaro", "killtastrophe", "killpocalypse", "killionaire", "rampage", "untouchable", "invincible",
    "kills_in_a_row_35", "kills_in_a_row_40", "extermination", "perfection",
];

/// A count from the settings kept to what makes sense (a 0 or a huge number from a hand's edit).
fn counted(value: f64, default: i64, low: i64, high: i64) -> i64 {
    if !value.is_finite() || value == 0.0 { default } else { (value as i64).clamp(low, high) }
}

/// A period as people read it.
pub fn period_words(period: Period) -> &'static str {
    match period {
        Period::All => "All time",
        Period::Season => "This season",
        Period::Month => "The last 30 days",
        Period::Week => "The last 7 days",
        Period::Day => "The last day",
    }
}

/// A game's kill feed's file name, as its post carries it (`games.id`).
pub(crate) fn kill_feed_file(game: i64) -> String {
    format!("kill-feed-{game}.txt")
}

impl Bot {
    /// The stats are on here.
    pub(crate) fn stats_on(&self) -> bool {
        self.settings.on("stats.enabled") && self.settings.mode() == "bot"
    }

    fn min_games(&self) -> i64 {
        counted(self.settings.number("stats.min_games"), 5, 1, 1000)
    }

    fn board_rows(&self) -> usize {
        counted(self.settings.number("stats.rows"), 10, 1, 25) as usize
    }

    /// A player's name as everyone reads it: as they chose when they linked (`/link show`), their game name, and never
    /// a name Vergil wouldn't let in a game (on its own "(name hidden)", beside a Discord name left out).
    pub(crate) fn shown_name(&self, cx: &Cx<'_>, player_id: &str, game_name: &str) -> String {
        let link: Option<(Option<String>, Option<String>)> = cx
            .db
            .query_row("SELECT l.shown, l.names FROM links l JOIN players p ON p.id = l.player WHERE p.player_id = ?1", [player_id.to_lowercase()], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        let unfit = self.name_unfit(cx, game_name);
        let Some((chosen, names)) = link.filter(|_| self.settings.on("link.enabled")) else {
            return if unfit { HIDDEN.to_owned() } else { clean(game_name) };
        };
        let member = names.and_then(|n| serde_json::from_str::<Value>(&n).ok()).and_then(|v| v.get("member").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
        let how = chosen.filter(|c| matches!(c.as_str(), "discord" | "game" | "both")).unwrap_or_else(|| self.settings.text("link.names"));
        match how.as_str() {
            "discord" if !member.is_empty() => clean(&member),
            "both" if !member.is_empty() && !unfit => format!("{} ({})", clean(&member), clean(game_name)),
            "both" if !member.is_empty() => clean(&member),
            _ if unfit => HIDDEN.to_owned(),
            _ => clean(game_name),
        }
    }

    /// A name Vergil wouldn't let in a game: one of its banned names in it.
    fn name_unfit(&self, cx: &Cx<'_>, name: &str) -> bool {
        let lower = name.to_lowercase();
        !lower.is_empty()
            && vergil::Book::new(cx.db).banned_names().is_ok_and(|rows| rows.iter().any(|row| !row.1.trim().is_empty() && lower.contains(&row.1.trim().to_lowercase())))
    }

    /// A leaderboard as a card. `past`: a past season's (`/leaderboard season`); a season board is otherwise of the
    /// season running, or between seasons of the one just ended.
    pub(crate) fn board_embed(&self, cx: &Cx<'_>, wanted: &Board, past: Option<&stats::seasons::Season>) -> Value {
        let shown_season = match past {
            Some(season) => Some(season.clone()),
            None if wanted.period == Period::Season => stats::seasons::shown(cx.db).ok().flatten(),
            None => None,
        };
        let mut reading = Reading::at(cx.clock.wall);
        reading.min_games = self.min_games();
        if let Some(season) = past {
            reading.between = Some((season.started, season.ended.unwrap_or(i64::MAX)));
        }
        let mut board = wanted.clone();
        board.rows = self.board_rows();
        if past.is_some() {
            board.period = Period::All; // its own span, by `between`
        }
        let rows = boards::board(cx.db, &board, &reading).unwrap_or_default();
        let rate = boards::stat_of(&wanted.stat).is_some_and(|s| s.rate);
        let mut text = String::new();
        for row in &rows {
            let games = if rate { format!(" ({} game{})", row.games, if row.games == 1 { "" } else { "s" }) } else { String::new() };
            let line = format!("**{}.** {} · {}{games}\n", row.place, self.shown_name(cx, &row.player_id, &row.name), row.shown);
            if text.len() + line.len() > MOST_TEXT {
                break; // 25 long names
            }
            text.push_str(&line);
        }
        let empty = match (&shown_season, wanted.period) {
            (None, Period::Season) => "No season has been played yet: faculty start one with !newseason.",
            (Some(season), Period::Season) if season.ended.is_some() => "No games were reported in that season.",
            _ => "Nobody yet: it fills up as games are reported.",
        };
        let server = wanted.server.map(|id| self.server_name(cx, id));
        let mut title = wanted.title(server.as_deref());
        if let Some(season) = &shown_season
            && (wanted.period == Period::Season || past.is_some())
        {
            let named = clean(&stats::seasons::named(season.id, &season.name));
            let over = if season.ended.is_some() { " (over)" } else { "" };
            title = format!("{} · {named}{over}", title.split(" · ").next().unwrap_or(&title));
        }
        let least = self.min_games();
        let footer = if rate { format!("At least {least} game{} to be on it · ", if least == 1 { "" } else { "s" }) } else { String::new() };
        json!({
            "title": crate::clean::cut(&title, 256),
            "description": if text.is_empty() { empty.to_owned() } else { text.trim_end().to_owned() },
            "color": self.settings.colour("blurple"),
            "footer": {"text": format!("{footer}From every game the servers reported")},
        })
    }

    /// Red against Blue: a period's score first when asked, the season's (running, just ended, or asked for), all time.
    pub(crate) fn red_blue_embed(&self, cx: &Cx<'_>, past: Option<stats::seasons::Season>, period: Option<Period>) -> Value {
        let season = past.or_else(|| stats::seasons::shown(cx.db).ok().flatten());
        let score = |r: &boards::RedBlue| format!("Red {} – {} Blue{}", r.red, r.blue, if r.ties > 0 { format!(", {} tied", r.ties) } else { String::new() });
        let mut lines = Vec::new();
        if let Some(period) = period.filter(|p| p.seconds().is_some())
            && let Ok(span) = boards::red_blue(cx.db, Some(cx.clock.wall - period.seconds().unwrap_or(0)), None)
        {
            lines.push(format!("**{}: {}**", period_words(period), score(&span)));
        }
        if let Some(season) = &season
            && let Ok(now) = boards::red_blue(cx.db, Some(season.started), season.ended)
        {
            let named = clean(&stats::seasons::named(season.id, &season.name));
            let until = match (season.ended, season.ends) {
                (Some(ended), _) => format!(", until <t:{ended}:D> (over)"),
                (None, Some(ends)) => format!(", until <t:{ends}:D>"),
                _ => String::new(),
            };
            lines.push(format!("**{}** in {named}, since <t:{}:D>{until}", score(&now), season.started));
        }
        if let Ok(ever) = boards::red_blue(cx.db, None, None) {
            lines.push(format!("All time: {}", score(&ever)));
        }
        if self.settings.on("sides.enabled") {
            let counts: Vec<(String, i64)> = cx
                .db
                .prepare("SELECT side, COUNT(*) FROM sides WHERE side IN ('red', 'blue') GROUP BY side")
                .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            if !counts.is_empty() {
                let of = |side: &str| counts.iter().find(|(s, _)| s == side).map_or(0, |(_, n)| *n);
                lines.push(format!("Fighting for Red: {} · for Blue: {} (`!side` in game)", of("red"), of("blue")));
            }
        }
        let title = match &season {
            Some(season) => format!("Red against Blue · season {}", season.id),
            None => "Red against Blue".to_owned(),
        };
        json!({"title": title, "description": lines.join("\n"), "color": self.settings.colour("blurple"), "footer": {"text": "Team games won, from every game the servers reported"}})
    }

    /// A player's service record as a card.
    pub(crate) fn record_embed(&self, cx: &Cx<'_>, card: &boards::Card) -> Value {
        let name = self.shown_name(cx, &card.player_id, &card.name);
        let played = card.wins + card.losses + card.ties;
        let mut line = format!("{} game{} · {} won, {} lost", card.games, if card.games == 1 { "" } else { "s" }, card.wins, card.losses);
        if card.ties > 0 {
            line.push_str(&format!(", {} tied", card.ties));
        }
        if played > 0 {
            line.push_str(&format!(" ({:.0}%)", card.win_rate() * 100.0));
        }
        let hours = card.seconds as f64 / 3600.0;
        let mut fields = vec![
            ("K/D".to_owned(), format!("{:.2}", card.kd())),
            ("Kills · deaths · assists".to_owned(), format!("{} · {} · {}", card.kills, card.deaths, card.assists)),
            ("Headshots".to_owned(), card.headshots.to_string()),
            ("Best streak".to_owned(), card.best_streak.to_string()),
            ("Time played".to_owned(), if hours < 100.0 { format!("{hours:.1} hours") } else { format!("{hours:.0} hours") }),
        ];
        if let Some((multi, n)) = &card.best_multi_kill {
            fields.push(("Best multi-kill".into(), format!("{} ×{n}", boards::words_of(multi))));
        }
        if let Some((spree, n)) = &card.best_spree {
            fields.push(("Best spree".into(), format!("{} ×{n}", boards::words_of(spree))));
        }
        if !card.medals.is_empty() {
            fields.push(("Medals".into(), card.medals.iter().map(|(m, n)| format!("{} ×{n}", boards::words_of(m))).collect::<Vec<_>>().join(", ")));
        }
        if let Some((weapon, n)) = &card.weapon {
            fields.push(("Most kills with".into(), format!("{} ({n})", boards::words_of(weapon))));
        }
        for (title, them) in [("Nemesis", &card.nemesis), ("Favourite victim", &card.victim)] {
            if let Some((id, their_name, n)) = them {
                fields.push((title.into(), format!("{} ({n})", self.shown_name(cx, id, their_name))));
            }
        }
        if let Some(official) = card.official.as_ref().filter(|o| !o.title.is_empty()) {
            let grade = official.grade.map(|g| format!(" grade {g}")).unwrap_or_default();
            fields.push(("Project Reclaimer rank".into(), format!("{}{grade} · {} EXP · as of <t:{}:R>", clean(&official.title), official.exp.unwrap_or(0), official.as_of)));
        }
        let tag = format!("{name} {}", card.player_id.chars().take(8).collect::<String>());
        let mut embed = json!({
            "title": crate::clean::cut(&format!("Service record · {tag}"), 256),
            "description": line,
            "color": self.settings.colour("blurple"),
            "fields": fields.into_iter().take(25).map(|(n, v)| json!({"name": n, "value": crate::clean::cut(&v, 1024), "inline": true})).collect::<Vec<_>>(),
            "footer": {"text": "From every game these servers reported"},
        });
        if card.last > 0
            && let Ok(at) = jiff::Timestamp::from_second(card.last)
        {
            embed["timestamp"] = json!(at.to_string());
        }
        embed
    }

    /// A game's kills, one a line, as kept with it: `None` once they're gone (or never were). Once its post carrying
    /// them goes up, Discord holds them, and the database keeps them only 2 days more (D22).
    pub(crate) fn kill_feed_text(&self, cx: &Cx<'_>, game: i64) -> Option<String> {
        let lines = stats::kills::feed(cx.db, game).ok().flatten()?;
        if lines.is_empty() {
            return None;
        }
        let mut names: std::collections::HashMap<(String, String), String> = std::collections::HashMap::new();
        let mut shown = |id: &str, name: &str| names.entry((id.to_owned(), name.to_owned())).or_insert_with(|| self.shown_name(cx, id, name)).clone();
        let mut out = String::new();
        for line in lines {
            let when = format!("{:02}:{:02}", line.at / 60, line.at % 60);
            let them = if line.victim.is_empty() { "someone".to_owned() } else { shown(&line.victim_id, &line.victim) };
            // Its medals, by the kill that earned them (decided 4 December 2026)
            let made = if line.medals.is_empty() { line.made_with() } else { format!("{} · {}", line.made_with(), line.medals.join(", ")) };
            let text = if line.killer.is_empty() {
                format!("{when} {them} died · {made}")
            } else if line.killer_id == line.victim_id {
                format!("{when} {them} killed themselves · {made}")
            } else {
                format!("{when} {} > {them} · {made}", shown(&line.killer_id, &line.killer))
            };
            out.push_str(&text);
            out.push('\n');
        }
        Some(out)
    }

    /// A finished game's Carnage Report (Halo 3's own name for it), with its files.
    fn carnage(&self, cx: &Cx<'_>, game: &boards::Summary) -> (Card, Vec<File>) {
        let map = if game.map.is_empty() { &game.variant } else { &game.map };
        let what: Vec<String> = [map.as_str(), if game.variant.is_empty() { game.mode.as_str() } else { game.variant.as_str() }].iter().filter(|t| !t.is_empty()).map(|t| clean(t)).collect();
        let score = if game.team_game { format!("**Red {} – {} Blue**", game.red.unwrap_or(0), game.blue.unwrap_or(0)) } else { String::new() };
        let mut winner = match game.winner.as_str() {
            "0" => "Red wins".to_owned(),
            "1" => "Blue wins".to_owned(),
            "tie" => "a tie".to_owned(),
            _ => String::new(),
        };
        if !game.team_game
            && let Some(first) = game.top.first()
        {
            winner = format!("{} wins", self.shown_name(cx, &first.player_id, &first.name));
        }
        let result: Vec<&str> = [score.as_str(), winner.as_str()].into_iter().filter(|t| !t.is_empty()).collect();
        let result = if result.is_empty() { "over".to_owned() } else { result.join(", ") };
        let line = say(&self.settings, "game.report", &[("what", &what.join(" · ")), ("result", &result), ("players", &game.players.to_string())]);
        let mut card = Card::new("games-report", line, heading(&self.settings, "taxes", "Carnage report"), lore::Part::Superintendent);
        if let Some(server) = game.server {
            card = card.on(server, &self.server_name(cx, server));
        }
        if !game.top.is_empty() {
            let top: Vec<String> = game
                .top
                .iter()
                .enumerate()
                .map(|(n, r)| format!("{}. {} · {} ({}/{})", if r.place > 0 { r.place } else { n as i64 + 1 }, self.shown_name(cx, &r.player_id, &r.name), r.score, r.kills, r.deaths))
                .collect();
            card.fields.push(("Top".into(), top.join("\n")));
        }
        if let Some(best) = &game.best_streak {
            card.fields.push(("Best streak".into(), format!("{} · {}", self.shown_name(cx, &best.player_id, &best.name), best.best_streak)));
        }
        let listed: Vec<String> = match self.settings.get("feed.games.rare_medals") {
            Value::Array(names) => names.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            _ => RARE_MEDALS.iter().map(|m| (*m).to_owned()).collect(),
        };
        let seen = boards::medal_counts(cx.db).unwrap_or_default();
        let mut rare: Vec<&(String, String, String, i64)> = game.medals.iter().filter(|(_, _, medal, _)| listed.contains(medal)).collect();
        rare.sort_by_key(|(_, name, medal, _)| (seen.get(medal).copied().unwrap_or(0), name.clone()));
        if !rare.is_empty() {
            let mut named: Vec<String> = rare
                .iter()
                .take(MOST_MEDALS)
                .map(|(id, name, medal, n)| format!("{}: {}{}", self.shown_name(cx, id, name), boards::words_of(medal), if *n > 1 { format!(" ×{n}") } else { String::new() }))
                .collect();
            if rare.len() > MOST_MEDALS {
                named.push(format!("and {} more", rare.len() - MOST_MEDALS));
            }
            card.fields.push(("Medals".into(), named.join(", ")));
        }
        let mut files = Vec::new();
        if self.settings.get("feed.games.kill_feed").as_bool().unwrap_or(true)
            && let Some(text) = self.kill_feed_text(cx, game.id)
        {
            files.push(File::new(&kill_feed_file(game.id), text.into_bytes()));
        }
        (card, files)
    }

    // ---- following games and seasons ------------------------------------------------------------------------------

    /// Each game reported since the last look: its Carnage Report in the games feed, with its files.
    pub(crate) fn follow_games(&mut self, cx: &Cx<'_>) {
        let from = self.stats_pointer(cx, "games", "SELECT COALESCE(MAX(id), 0) FROM games");
        let games: Vec<(i64, String, i64)> = cx
            .db
            .prepare("SELECT id, game_id, (SELECT COUNT(*) FROM game_players gp WHERE gp.game = g.id) FROM games g WHERE id > ?1 ORDER BY id LIMIT ?2")
            .and_then(|mut s| s.query_map(db::rusqlite::params![from, GAMES_AT_ONCE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
            .unwrap_or_default();
        for (id, game_id, players) in games {
            let least = self.settings.feed("games").get("min_players").and_then(Value::as_i64).unwrap_or(2);
            if players < least || !self.settings.feed_on("games") {
                self.set_stats_pointer(cx, "games", id);
                continue; // a game with too few players isn't news
            }
            let Some(summary) = boards::game_summary(cx.db, &game_id, 3).ok().flatten() else {
                self.set_stats_pointer(cx, "games", id);
                continue;
            };
            let (mut card, files) = self.carnage(cx, &summary);
            let film = match self.film_of(cx, &summary) {
                Film::Waiting => return, // its film may still land: this game, and those after it, wait
                film => film,
            };
            self.set_stats_pointer(cx, "games", id);
            card.files = files;
            match film {
                Film::Here(file) => card.files.push(file),
                Film::TooBig(line) => card.line.push_str(&format!("\n{line}")),
                _ => {}
            }
            card.keep_as = format!("game:{id}");
            self.deliver(cx, card);
        }
    }

    /// A season begun, or over, since the last look: its card in the games feed.
    pub(crate) fn follow_seasons(&mut self, cx: &Cx<'_>) {
        let from = self.stats_pointer(cx, "seasons", "SELECT COALESCE(MAX(id), 0) FROM seasons");
        let begun: Vec<i64> = cx
            .db
            .prepare("SELECT id FROM seasons WHERE id > ?1 ORDER BY id")
            .and_then(|mut s| s.query_map([from], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for id in begun {
            self.set_stats_pointer(cx, "seasons", id);
            if let Ok(Some(season)) = stats::seasons::numbered(cx.db, id) {
                let until = season.ends.map(|e| format!(", until <t:{e}:f>")).unwrap_or_default();
                let named = clean(&stats::seasons::named(season.id, &season.name));
                let line = say(&self.settings, "game.season_started", &[("season", &named), ("until", &until)]);
                self.deliver(cx, Card::new("games-season", line, heading(&self.settings, "hello", "New season"), lore::Part::Superintendent));
            }
        }
        // Over: each season ended and not said yet (marked once said, so a restart doesn't say it again)
        let ended: Vec<i64> = cx
            .db
            .prepare("SELECT id FROM seasons WHERE ended IS NOT NULL AND ended >= ?1 - 86400 ORDER BY id")
            .and_then(|mut s| s.query_map([cx.clock.wall], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for id in ended {
            let key = format!("season-over:{id}");
            if store::post(cx.db, &key).ok().flatten().is_some() {
                continue;
            }
            let _ = store::set_post(cx.db, &key, None, Some("said"), cx.clock.wall);
            let Ok(Some(season)) = stats::seasons::numbered(cx.db, id) else { continue };
            self.sides_season_over(cx);
            let card = self.season_over(cx, &season);
            self.deliver(cx, card);
        }
    }

    fn season_over(&self, cx: &Cx<'_>, season: &stats::seasons::Season) -> Card {
        let r = boards::red_blue(cx.db, Some(season.started), season.ended).unwrap_or_default();
        let outcome = if r.red > r.blue { "Red takes it" } else if r.blue > r.red { "Blue takes it" } else { "Neither side takes it" };
        let named = clean(&stats::seasons::named(season.id, &season.name));
        let ties = if r.ties > 0 { format!(", {} tied", r.ties) } else { String::new() };
        let line = say(&self.settings, "game.season_ended", &[("season", &named), ("score", &format!("**Red {} – {} Blue**", r.red, r.blue)), ("ties", &ties), ("outcome", outcome)]);
        let mut card = Card::new("games-season", line, heading(&self.settings, "last train", "Season over"), lore::Part::Superintendent);
        for (stat, title) in [("kills", "Most kills"), ("wins", "Most wins")] {
            let mut board = Board::of(stat, Period::All);
            board.rows = 1;
            let mut reading = Reading::at(cx.clock.wall);
            reading.min_games = self.min_games();
            reading.between = Some((season.started, season.ended.unwrap_or(i64::MAX)));
            reading.ties = true;
            let best = boards::board(cx.db, &board, &reading).unwrap_or_default();
            if let Some(first) = best.first() {
                let mut named: Vec<String> = best.iter().take(MOST_TIED).map(|row| self.shown_name(cx, &row.player_id, &row.name)).collect();
                if best.len() > MOST_TIED {
                    named.push(format!("and {} more", best.len() - MOST_TIED));
                }
                card.fields.push((title.into(), format!("{} · {}", named.join(", "), first.shown)));
            }
        }
        card
    }

    fn stats_pointer(&self, cx: &Cx<'_>, name: &str, top: &str) -> i64 {
        let key = format!("follow:{name}");
        match store::post(cx.db, &key).ok().flatten().and_then(|(_, v, _)| v).and_then(|v| v.parse().ok()) {
            Some(at) => at,
            None => {
                // Where following starts: now (nothing of the past is posted)
                let at: i64 = cx.db.query_row(top, [], |r| r.get(0)).unwrap_or(0);
                self.set_stats_pointer(cx, name, at);
                at
            }
        }
    }

    fn set_stats_pointer(&self, cx: &Cx<'_>, name: &str, at: i64) {
        let _ = store::set_post(cx.db, &format!("follow:{name}"), None, Some(&at.to_string()), cx.clock.wall);
    }

    // ---- the boards, kept ---------------------------------------------------------------------------------------

    /// The boards `[leaderboards]` lists, each one message in its channel, brought up to date every `update_minutes`
    /// (an edit only when one changed); one taken off the list has its message taken down. All time's first, the
    /// season's below them, in `season_channel` when it's one the bot can post in.
    pub(crate) fn keep_boards(&mut self, cx: &Cx<'_>) {
        let on = self.settings.on("leaderboards.enabled") && self.stats_on();
        let entries: Vec<String> = if on { self.settings.list("leaderboards.boards") } else { Vec::new() };
        let shape = format!("{entries:?}{}{}{}{}", self.settings.text("leaderboards.channel"), self.settings.text("leaderboards.season_channel"), self.board_rows(), self.min_games());
        let every = std::time::Duration::from_secs_f64(self.settings.number("leaderboards.update_minutes").clamp(FLOOR_MINUTES, 1440.0) * 60.0);
        if self.boards_kept.as_ref().is_some_and(|(at, was)| *was == shape && cx.clock.mono.duration_since(*at) < every) {
            return;
        }
        self.boards_kept = Some((cx.clock.mono, shape));
        let channel = if on { self.channel_id(&self.settings.text("leaderboards.channel")) } else { String::new() };
        let season_channel = {
            let wanted = self.channel_id(&self.settings.text("leaderboards.season_channel"));
            if wanted.is_empty() || self.blocked.contains_key(&format!("channel:{wanted}")) { channel.clone() } else { wanted }
        };
        let is_season = |entry: &str| {
            let words: Vec<&str> = entry.split_whitespace().collect();
            words.first() == Some(&RED_BLUE) || (words.len() == 2 && words[1] == "season")
        };
        let mut ordered: Vec<&String> = entries.iter().filter(|e| !is_season(&e.to_lowercase())).collect();
        ordered.extend(entries.iter().filter(|e| is_season(&e.to_lowercase())));
        let mut wanted: Vec<(String, String, Value)> = Vec::new();
        if !channel.is_empty() {
            for (n, entry) in ordered.into_iter().enumerate() {
                let entry = entry.trim().to_lowercase();
                let key = format!("{BOARD_KEY}{n}:{entry}");
                let place = if is_season(&entry) { season_channel.clone() } else { channel.clone() };
                if entry == RED_BLUE {
                    wanted.push((key, place, self.red_blue_embed(cx, None, None)));
                } else if let Some(board) = board_of_entry(&entry) {
                    wanted.push((key, place, self.board_embed(cx, &board, None)));
                } else {
                    self.say_once(&format!("board:{entry}"), crate::bot::Level::Warning, format!("[leaderboards] boards: {entry:?} isn't a board (a stat, then all, season, month, week or day), so it's left out"));
                }
            }
        }
        for (key, _) in store::posts_like(cx.db, BOARD_KEY).unwrap_or_default() {
            if !key.ends_with(":said") && !wanted.iter().any(|(k, _, _)| *k == key) {
                self.take_down(cx, &key);
            }
        }
        for (key, place, embed) in wanted {
            self.keep(cx, &key, &place, json!({"embeds": [embed], "allowed_mentions": {"parse": []}}), "a leaderboard");
        }
    }

    // ---- the commands ---------------------------------------------------------------------------------------------

    /// `/stats [player]`: a player's service record; yours once you've linked.
    pub(crate) fn stats_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.stats_on() {
            self.answer(cx, i, "The stats aren't switched on here.", None);
            return;
        }
        let typed = self.meant(&i.option("player"));
        let mine = crate::links::player_of(cx.db, &i.who().id());
        let (player_id, name) = if !typed.trim().is_empty() {
            match self.stats_player(cx, &typed) {
                Ok(found) => found,
                Err(text) => {
                    self.answer(cx, i, &text, None);
                    return;
                }
            }
        } else if let Some(mine) = mine {
            mine
        } else {
            let text = if self.settings.on("link.enabled") { "Whose? Give their name in game, or link yours: type **!link** in game." } else { "Whose? Give their name in game." };
            self.answer(cx, i, text, None);
            return;
        };
        let rarity = boards::medal_counts(cx.db).unwrap_or_default();
        match boards::card(cx.db, &player_id, &rarity, 5).ok().flatten() {
            Some(card) => {
                let embed = self.record_embed(cx, &card);
                self.show_stats(cx, i, embed);
            }
            None => self.answer(cx, i, &format!("No reported games for {} yet: a game counts once its server reports it.", clean(&name)), None),
        }
    }

    /// `/leaderboard [stat] [period] [server] [map] [mode] [season]`.
    pub(crate) fn leaderboard_command(&mut self, cx: &Cx<'_>, i: &Interaction) {
        if !self.stats_on() {
            self.answer(cx, i, "The stats aren't switched on here.", None);
            return;
        }
        let typed = i.option("stat");
        let wanted = if typed.trim().is_empty() { "kills".to_owned() } else { typed.trim().to_lowercase() };
        let wanted = boards::STATS.iter().find(|s| s.key == wanted || s.title.to_lowercase() == wanted).map_or(wanted, |s| s.key.to_owned());
        if wanted != RED_BLUE && !boards::known(&wanted) {
            self.answer(cx, i, &format!("There's no {} to count: pick one from the list as you type.", clean(&typed)), None);
            return;
        }
        let season: i64 = i.option("season").trim().parse().unwrap_or(0);
        let past = if season > 0 { stats::seasons::numbered(cx.db, season).ok().flatten() } else { None };
        if season > 0 && past.is_none() {
            self.answer(cx, i, &format!("There's no season {season}."), None);
            return;
        }
        let period = Period::parse(&i.option("period"));
        if wanted == RED_BLUE {
            let embed = self.red_blue_embed(cx, past, period);
            self.show_stats(cx, i, embed);
            return;
        }
        let mut board = Board::of(&wanted, if past.is_some() { Period::Season } else { period.unwrap_or(Period::All) });
        let server = i.option("server");
        if !server.trim().is_empty() {
            board.server = cx.db.query_row("SELECT id FROM servers WHERE lower(name) = lower(?1)", [server.trim()], |r| r.get(0)).ok();
            if board.server.is_none() {
                self.answer(cx, i, &format!("There's no server called {}.", clean(&server)), None);
                return;
            }
        }
        board.map = i.option("map").trim().to_owned();
        board.mode = i.option("mode").trim().to_owned();
        let embed = self.board_embed(cx, &board, past.as_ref());
        self.show_stats(cx, i, embed);
    }

    /// Privately, as the host's default is (`stats.private`), or for the channel.
    fn show_stats(&mut self, cx: &Cx<'_>, i: &Interaction, embed: Value) {
        let body = json!({"embeds": [embed]});
        if self.settings.get("stats.private").as_bool().unwrap_or(true) {
            let lasts = self.lasts_of("looks_minutes");
            self.answer_with(cx, i, body, lasts);
        } else {
            let lasts = self.lasts_of("public_minutes");
            self.public_with(cx, i, body, lasts);
        }
    }

    /// The player `/stats` means: one in the stats by name, a whole ID, or the start of one.
    fn stats_player(&self, cx: &Cx<'_>, typed: &str) -> Result<(String, String), String> {
        let typed = typed.trim();
        let lower = typed.to_lowercase();
        if lower.len() >= 8 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
            let found: Vec<(String, String)> = cx
                .db
                .prepare("SELECT player_id, name FROM players WHERE player_id LIKE ?1 || '%' LIMIT 11")
                .and_then(|mut s| s.query_map([&lower], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            if found.len() == 1 {
                return Ok(found[0].clone());
            }
        }
        let found: Vec<(String, String)> = cx
            .db
            .prepare("SELECT DISTINCT p.player_id, p.name FROM players p JOIN game_players gp ON gp.player = p.id WHERE lower(p.name) = ?1 LIMIT 11")
            .and_then(|mut s| s.query_map([&lower], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        match found.len() {
            1 => Ok(found[0].clone()),
            0 => match boards::by_stats_name(cx.db, typed).ok().flatten() {
                Some(one) => Ok(one),
                None => Err(format!("No reported games for {} yet: a game counts once its server reports it.", clean(typed))),
            },
            _ => {
                let shown: Vec<String> = found.iter().take(10).map(|(id, name)| format!("{} {}", clean(name), &id[..8.min(id.len())])).collect();
                Err(format!("More than one player has played as {}: {}. Pick the one you mean from the list as you type, or give the start of their ID.", clean(typed), shown.join(", ")))
            }
        }
    }

    /// What `/stats` and `/leaderboard` offer as someone types.
    pub(crate) fn stats_choices(&mut self, cx: &Cx<'_>, option: &str, typed: &str) -> Vec<Value> {
        match option {
            "player" => {
                let lower = typed.to_lowercase();
                let found: Vec<(String, String)> = cx
                    .db
                    .prepare("SELECT p.player_id, p.name FROM players p WHERE EXISTS (SELECT 1 FROM game_players gp WHERE gp.player = p.id) AND lower(p.name) LIKE '%' || ?1 || '%' ORDER BY p.last_seen DESC LIMIT 25")
                    .and_then(|mut s| s.query_map([&lower], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                    .unwrap_or_default();
                found
                    .into_iter()
                    .map(|(id, name)| {
                        let label = format!("{} {}", crate::clean::cut(&name, 80), &id[..8.min(id.len())]);
                        let value = self.opaque(&id);
                        json!({"name": label, "value": value})
                    })
                    .collect()
            }
            "stat" => {
                let lower = typed.to_lowercase();
                let mut out: Vec<Value> = boards::STATS.iter().filter(|s| s.key.contains(&lower) || s.title.to_lowercase().contains(&lower)).map(|s| json!({"name": s.title, "value": s.key})).collect();
                if RED_BLUE.contains(&lower) {
                    out.push(json!({"name": "Red against Blue", "value": RED_BLUE}));
                }
                for kind in ["medal", "weapon"] {
                    for name in boards::choices(cx.db, kind, typed, 10).unwrap_or_default() {
                        out.push(json!({"name": boards::words_of(&name), "value": format!("{kind}:{name}")}));
                    }
                }
                out.truncate(25);
                out
            }
            "server" | "map" | "mode" => boards::choices(cx.db, option, typed, 25).unwrap_or_default().into_iter().map(|n| json!({"name": crate::clean::cut(&n, 100), "value": crate::clean::cut(&n, 100)})).collect(),
            _ => Vec::new(),
        }
    }
}

impl Bot {
    /// A post kept in place under `key` in `channel`: posted once, edited when what it says changes, posted again in
    /// a new channel (the old one taken down).
    pub(crate) fn keep(&mut self, cx: &Cx<'_>, key: &str, channel: &str, body: Value, what: &str) {
        use crate::outbox::{Priority, Queued};
        use crate::rest::{Call, Method};
        if channel.is_empty() || self.blocked.contains_key(&format!("channel:{channel}")) || self.outbox.has_key(key) {
            return;
        }
        let said = body.to_string();
        let same = store::post(cx.db, &format!("{key}:said")).ok().flatten().and_then(|(_, v, _)| v) == Some(said.clone());
        let kept = store::post(cx.db, key).ok().flatten().map(|(message, value, at)| (message, value.map(|v| place_of(&v)), at));
        match kept {
            Some((Some(message), Some(place), _)) if place == channel && !message.is_empty() => {
                if same {
                    return;
                }
                let call = Call::new(Method::Patch, format!("channels/{channel}/messages/{message}"), Some(body));
                self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), what, crate::bot::Then::KeptEdit { key: key.to_owned() }).keyed(key).tagged(format!("channel:{channel}")));
            }
            other => {
                if let Some((Some(message), Some(place), _)) = other
                    && !message.is_empty()
                    && !place.is_empty()
                {
                    let call = Call::new(Method::Delete, format!("channels/{place}/messages/{message}"), None);
                    self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{place}"), "a kept post that moved", crate::bot::Then::Nothing));
                }
                let call = Call::new(Method::Post, format!("channels/{channel}/messages"), Some(body));
                self.put(cx, Queued::new(call, Priority::Status, format!("channel:{channel}"), what, crate::bot::Then::Kept { key: key.to_owned(), channel: channel.to_owned(), pin: false }).keyed(key).tagged(format!("channel:{channel}")));
            }
        }
        let _ = store::set_post(cx.db, &format!("{key}:said"), None, Some(&said), cx.clock.wall);
    }

    /// A kept post taken down, and forgotten.
    pub(crate) fn take_down(&mut self, cx: &Cx<'_>, key: &str) {
        use crate::outbox::{Priority, Queued};
        use crate::rest::{Call, Method};
        if let Ok(Some((Some(message), Some(value), _))) = store::post(cx.db, key)
            && !message.is_empty()
            && let place = place_of(&value)
            && !place.is_empty()
        {
            let call = Call::new(Method::Delete, format!("channels/{place}/messages/{message}"), None);
            self.put(cx, Queued::new(call, Priority::Chat, format!("channel:{place}"), "a kept post no longer wanted", crate::bot::Then::Nothing));
        }
        let _ = store::forget_post(cx.db, key);
        let _ = store::forget_post(cx.db, &format!("{key}:said"));
    }

    /// A game's theater film (D21; see `films.rs`): here, too big for a post here (said, never read), not landed
    /// yet, or none (recording off, a game under 10 seconds, a write error, or `feed.games.film` off).
    pub(crate) fn film_of(&self, cx: &Cx<'_>, game: &boards::Summary) -> Film {
        if !self.settings.get("feed.games.film").as_bool().unwrap_or(true) {
            return Film::None;
        }
        let Some(folder) = game.server.and_then(|s| self.servers.get(&s)).and_then(|s| s.films.clone()) else { return Film::None };
        let server = game.server.unwrap_or(0);
        // Already a game's: by its name and its SHA-256, as a name comes back once the oldest films go (0.10.15)
        let taken = |key: &str| store::post(cx.db, &format!("film:{server}:{key}")).ok().flatten().is_some();
        let Some(film) = crate::films::film_for(std::path::Path::new(&folder), game.ended, &taken) else {
            return if cx.clock.wall - game.ended < crate::films::WAIT_SECONDS { Film::Waiting } else { Film::None };
        };
        let _ = store::set_post(cx.db, &format!("film:{server}:{}", film.key()), None, Some(&game.id.to_string()), cx.clock.wall);
        let limit = self.upload_limit();
        if film.size as usize > limit {
            return Film::TooBig(crate::bot::left_out(&film.name, film.size, limit));
        }
        match std::fs::read(&film.path) {
            Ok(bytes) => Film::Here(File::new(&film.name, bytes)),
            Err(_) => Film::None,
        }
    }
}

/// What came of looking for a game's film.
pub(crate) enum Film {
    /// Read, to go with the post.
    Here(File),
    /// Bigger than a post here takes: said in it.
    TooBig(String),
    /// Not landed yet: the post waits.
    Waiting,
    /// None.
    None,
}

/// The channel a kept post is in, from its row: its ID, or the Python version's `[channel, what it said]` (rows the
/// exporter brought over); "" when it's neither (never put in a request).
pub fn place_of(value: &str) -> String {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return value.to_owned();
    }
    serde_json::from_str::<Value>(value)
        .ok()
        .and_then(|v| v.get(0).and_then(Value::as_str).map(str::to_owned))
        .filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or_default()
}

/// A line of `[leaderboards] boards` ("kills season", "medal:overkill week") as the board it means.
pub fn board_of_entry(entry: &str) -> Option<Board> {
    let words: Vec<&str> = entry.split_whitespace().collect();
    if words.is_empty() || words[0] == RED_BLUE || words.len() > 2 {
        return None;
    }
    let period = match words.get(1) {
        Some(word) => Period::parse(word)?,
        None => Period::All,
    };
    boards::known(words[0]).then(|| Board::of(words[0], period))
}
