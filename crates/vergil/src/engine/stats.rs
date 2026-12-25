//! The stats in game (the Python version's `servers/stats.py`, 0.6.1): `!stats`, a player's record from every game
//! reported; `!season`, the season running and Red against Blue in it, or a past one's by its number; and faculty's
//! `!newseason` and `!endseason` (decided 3 November 2026: only faculty start or end one, and one with no
//! length runs until faculty end it). The queries are `crates/stats`'; a season begun or ended is said in the log as
//! the service says one whose time ran out (`stats.season`), for the record and, later, Discord.

use std::collections::HashMap;

use stats::seasons::Season;

use super::commands::Caller;
use super::{Cx, Level, Vergil};
use crate::action::describe_left;
use crate::find::Scope;
use crate::time::{is_time, parse_time};

/// The longest a season's number is read as one: `!season 1234567` is no season (the Python version's audit 7.7).
const LONGEST_NUMBER: usize = 6;

/// A time as typed, in words, its unit kept: `30d` is "30 days", `2w` "2 weeks" (the Python version's
/// `describe_time`; Vergil's own never says weeks, as the hosts' lists write days).
fn as_typed(word: &str) -> String {
    let (digits, unit) = word.split_at(word.len() - 1);
    let count: u64 = digits.parse().unwrap_or(0);
    let unit = match unit.to_ascii_lowercase().as_str() {
        "s" => "second",
        "m" => "minute",
        "h" => "hour",
        "d" => "day",
        _ => "week",
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

impl Vergil {
    /// `!stats [player]`: their record (or the caller's), from every game reported, short as game chat wraps.
    pub(super) fn stats_command(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let (id, name) = if rest.trim().is_empty() {
            if c.id.is_empty() {
                c.reply("Name a player.");
                return;
            }
            (c.id.clone(), c.name.clone())
        } else {
            let Some((target, _, _)) = self.target(cx, c, rest, Scope::Seen, true, &|_| false) else { return };
            (target.id, target.name)
        };
        // The card's medals aren't in the line: none asked for, so the medals' rarity isn't counted
        match self.db("the stats", stats::boards::card(cx.book.conn(), &id, &HashMap::new(), 0)) {
            Some(card) => c.reply(stats::boards::in_game_line(&card)),
            None => c.reply(format!("No reported games for {name} yet: a game counts once its server reports it.")),
        }
    }

    /// `!season [number]`: the season running (between seasons, the one just ended: decided 3 November 2026) and Red
    /// against Blue in it; or a past season's, by its number.
    pub(super) fn season_command(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        let conn = cx.book.conn();
        let asked = rest.trim();
        if !asked.is_empty() {
            let number = asked.trim_start_matches('#');
            let read = !number.is_empty() && number.len() <= LONGEST_NUMBER && number.bytes().all(|b| b.is_ascii_digit());
            let season = if read { self.db("the seasons", stats::seasons::numbered(conn, number.parse().unwrap_or(0))) } else { None };
            match season {
                Some(season) => {
                    let words = self.season_words(cx, &season);
                    c.reply(format!("{words}."));
                }
                None => c.reply(format!("There's no season {asked}: {p}season alone says the one running.")),
            }
            return;
        }
        match self.db("the seasons", stats::seasons::shown(conn)) {
            Some(season) => {
                let words = self.season_words(cx, &season);
                c.reply(format!("{words}."));
            }
            None => {
                let score = self.db("Red against Blue", stats::boards::red_blue(conn, None, None));
                c.reply(format!(
                    "No season running: faculty starts one with {p}newseason. All time: Red {}, Blue {}.",
                    score.red, score.blue
                ));
            }
        }
    }

    /// "Season 2 (Winter), 3 days old, until faculty end it: Red 4, Blue 2, 1 tied". One that's over says so, and
    /// how long it ran (the Python version called it "N days old" as if it still ran).
    fn season_words(&mut self, cx: &Cx<'_>, season: &Season) -> String {
        let now = cx.clock.wall;
        let score = self.db("Red against Blue", stats::boards::red_blue(cx.book.conn(), Some(season.started), season.ended));
        let when = match (season.ended, season.ends) {
            (Some(ended), _) => format!("over after {}", describe_left(ended - season.started)),
            (None, Some(ends)) => format!("{} old, ends in {}", describe_left(now - season.started), describe_left(ends - now)),
            (None, None) => format!("{} old, until faculty end it", describe_left(now - season.started)),
        };
        let ties = if score.ties > 0 { format!(", {} tied", score.ties) } else { String::new() };
        format!("{}, {when}: Red {}, Blue {}{ties}", stats::seasons::named(season.id, &season.name), score.red, score.blue)
    }

    /// `!newseason [name] [length]`: the season running ended, and the next begun: for good, or for the time given
    /// last (30d). A time of 0 is refused (the Python version began a season that ended at the next look).
    pub(super) fn new_season(&mut self, cx: &Cx<'_>, c: &mut Caller, rest: &str) {
        let p = self.settings.prefix.clone();
        let now = cx.clock.wall;
        let mut words: Vec<&str> = rest.split_whitespace().collect();
        let mut length = None;
        if let Some(last) = words.last().copied().filter(|word| is_time(word)) {
            let seconds = match parse_time(last) {
                Ok(seconds) => i64::try_from(seconds).ok().filter(|s| now.checked_add(*s).is_some()),
                Err(why) => {
                    c.reply(why.to_string());
                    return;
                }
            };
            let Some(seconds) = seconds else {
                c.reply(crate::time::TimeError::TooLong(last.to_owned()).to_string());
                return;
            };
            words.pop();
            length = Some((seconds, as_typed(last)));
        }
        let begun = stats::seasons::start(cx.book.conn(), &words.join(" "), length.as_ref().map(|(s, _)| *s), &c.name, now);
        let Some(begun) = self.db("the seasons", begun.map(Some)) else {
            c.reply("The season couldn't be begun: Huragok couldn't write it down.");
            return;
        };
        if let Some(ended) = &begun.ended {
            self.season_over(cx, ended);
        }
        let named = stats::seasons::named(begun.season.id, &begun.season.name);
        let lasting = length.as_ref().map_or_else(|| ", until faculty end it".to_owned(), |(_, words)| format!(", for {words}"));
        self.log(Level::Info, None, "stats.season", format!("{} began {named}{lasting}", c.name));
        let over = begun.ended.map(|ended| format!("Season {} is over. ", ended.id)).unwrap_or_default();
        let runs = match &length {
            Some((_, words)) => format!(", for {words}."),
            None => format!(": it runs until faculty type {p}endseason."),
        };
        c.reply(format!("{over}{named} has begun{runs}"));
    }

    /// `!endseason`: the season running, ended.
    pub(super) fn end_season(&mut self, cx: &Cx<'_>, c: &mut Caller) {
        match self.db("the seasons", stats::seasons::end(cx.book.conn(), &c.name, cx.clock.wall)) {
            Some(season) => {
                self.season_over(cx, &season);
                c.reply(format!("{} is over.", stats::seasons::named(season.id, &season.name)));
            }
            None => c.reply("No season is running."),
        }
    }

    /// A season ended, said as the service says one whose time ran out: who ended it, and Red against Blue in it.
    fn season_over(&mut self, cx: &Cx<'_>, season: &Season) {
        let score = self.db("Red against Blue", stats::boards::red_blue(cx.book.conn(), Some(season.started), season.ended));
        let by = season.ended_by.clone().unwrap_or_default();
        let named = stats::seasons::named(season.id, &season.name);
        self.log(Level::Info, None, "stats.season", format!("{named} is over ({by}): Red {}, Blue {}", score.red, score.blue));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seasons_length_is_said_as_it_was_typed() {
        assert_eq!(as_typed("30d"), "30 days");
        assert_eq!(as_typed("2W"), "2 weeks");
        assert_eq!(as_typed("1h"), "1 hour");
        assert_eq!(as_typed("90m"), "90 minutes");
    }
}
