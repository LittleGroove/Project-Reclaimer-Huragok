//! Games the server couldn't play, from the lines 0.10.8 and 0.10.9 write (read with `serverlog`, as the service
//! reads them), into the book.

use serverlog::{GameSkip, SkipKind, parse_console_line, parse_log_line};
use warnings::skips::{self, Act, PASSING, Skips};
use warnings::{Book, Change};

use crate::{database, ids, raised};

/// One server's skips heard into the book, as the service does.
struct Heard {
    db: db::Db,
    book: Book,
    skips: Skips,
    now: i64,
    changes: Vec<Change>,
}

impl Heard {
    fn new() -> Heard {
        Heard { db: database(), book: Book::default(), skips: Skips::default(), now: 1_000_000, changes: Vec::new() }
    }

    fn hear(&mut self, skip: &GameSkip) {
        for act in self.skips.heard(skip, self.now, "11:34") {
            match act {
                Act::Set(finding) => self.changes.extend(self.book.set(self.db.conn(), 1, "skips", finding, self.now)),
                Act::Clear { rules, key } => {
                    let gone = self.book.clear_where(self.db.conn(), 1, |w| rules.contains(&w.rule.id) && w.id.ends_with(&format!(":{key}")));
                    self.changes.extend(gone);
                }
            }
        }
    }

    fn console(&mut self, line: &str) {
        match parse_console_line(line).map(|parsed| parsed.event) {
            Some(serverlog::ConsoleEvent::GameSkip(skip)) => self.hear(&skip),
            Some(serverlog::ConsoleEvent::Started { .. }) => {} // its game started again by the program's own supervisor
            other => panic!("not a game skip: {other:?} ({line})"),
        }
        self.now += 2;
    }

    fn log(&mut self, line: &str) {
        match parse_log_line(line, None).map(|parsed| parsed.event) {
            Some(serverlog::LogEvent::GameSkip(skip)) => self.hear(&skip),
            other => panic!("not a game skip: {other:?} ({line})"),
        }
        self.now += 2;
    }

    fn text(&self, rule: &str) -> String {
        self.book.of(1).into_iter().find(|s| s.warning.rule.id == rule).map(|s| s.warning.text).unwrap_or_default()
    }

    /// The program itself started again (Huragok started it): what lasts until then ends.
    fn program_started(&mut self) {
        let gone = self.book.clear_where(self.db.conn(), 1, |w| skips::ENDED_BY_A_START.contains(&w.rule.id));
        self.changes.extend(gone);
    }
}

fn skip(what: SkipKind, game: &str) -> GameSkip {
    GameSkip { what, game: game.into(), server: None, reason: None, times: None, of: None, wait: None, skip: None }
}

#[test]
fn a_game_skipped_is_seen_once_until_its_skip_ends_and_one_skipped_for_good_until_the_program_starts_again() {
    // The Python version's test_a_game_skipped_is_seen_until_its_skip_ends_or_the_server_starts
    let mut heard = Heard::new();
    let skipped = GameSkip {
        times: Some(3),
        reason: Some("its cache is damaged".into()),
        skip: Some("30 minutes".into()),
        ..skip(SkipKind::Skipped, "Slayer on Guardian")
    };
    heard.hear(&skipped);
    heard.hear(&skipped); // the same line from its log: once
    assert_eq!(raised(&heard.changes), ["plays-game-skipped:slayer on guardian"]);
    let warning = heard.book.of(1)[0].warning.clone();
    assert!(warning.rule.shows.discord && warning.kind() == warnings::Kind::Seen);
    assert!(warning.text.starts_with("Slayer on Guardian was skipped at 11:34") && warning.text.contains("skips it for 30 minutes"));
    assert_eq!(warning.until, Some(1_000_000 + 30 * 60 + skips::SKIP_GRACE), "its while, and five minutes");
    heard.hear(&skip(SkipKind::SkipEnded, "Slayer on Guardian"));
    assert!(ids(&heard.book, 1).is_empty(), "its skip ran out");
    heard.hear(&GameSkip { reason: Some("too big".into()), ..skip(SkipKind::Unplayable, "Forge on Big") });
    assert_eq!(ids(&heard.book, 1), ["plays-game-unplayable:forge on big"]);
    assert_eq!(heard.book.of(1)[0].warning.until, None, "until the program starts again");
    heard.console(r#"11:34:07 [server] "Alpha" on port 46940: Slayer on Guardian (pid 42)"#); // its game, again: kept
    assert_eq!(ids(&heard.book, 1), ["plays-game-unplayable:forge on big"]);
    heard.program_started();
    assert!(ids(&heard.book, 1).is_empty());
}

#[test]
fn a_retry_passes_after_30_minutes() {
    // The Python version's test_a_retry_passes_and_a_refused_reload_lasts_until_one_goes_through (its retry)
    let mut heard = Heard::new();
    heard.hear(&GameSkip { times: Some(1), reason: Some("damaged".into()), ..skip(SkipKind::Retry, "Slayer on Guardian") });
    assert_eq!(ids(&heard.book, 1), ["plays-game-retried:slayer on guardian"]);
    assert!(heard.book.lapse(heard.db.conn(), 1, heard.now + PASSING - 1).is_empty());
    let gone = heard.book.lapse(heard.db.conn(), 1, heard.now + PASSING);
    assert_eq!(crate::cleared(&gone), ["plays-game-retried:slayer on guardian"]);
}

#[test]
fn zero_ten_nines_own_lines_name_the_game_and_its_skip_outlasts_its_games_restart() {
    // The Python version's test_0_10_9s_own_lines_name_the_game_and_its_skip_lasts_past_its_games_restart: its
    // supervisor gives the game by its number in the playlist, the game's own line by its name; between the tries its
    // supervisor starts the game again, keeping the skip. Huragok said "1's map failed to load" and "1 was skipped"
    let mut heard = Heard::new();
    heard.log("[server] a game change failed: Slayer on Albatross Battle Sandtrap could not be loaded (Halo 3's error 11: TheFailBoat): the server starts again");
    heard.console(r#"11:34:06 [server] "Alpha": the map of its game 1 failed to load (a map's load failed, so its game ended), 1 of 3 times in a row: starting it again in 1 s. See C:\x\server.log."#);
    heard.console(r#"11:34:07 [server] "Alpha" on port 46940: Slayer on Albatross Battle Sandtrap (pid 42)"#);
    assert!(heard.text("plays-game-load-failed").starts_with("Slayer on Albatross Battle Sandtrap couldn't be loaded at "));
    assert!(heard.text("plays-game-retried").starts_with("Slayer on Albatross Battle Sandtrap's map failed to load at "));
    heard.log("[server] a game change failed: Slayer on Albatross Battle Sandtrap could not be loaded (Halo 3's error 11: TheFailBoat): the server starts again");
    heard.console(r#"11:39:48 [server] "Alpha": the map of its game 1 failed to load 3 times in a row (a map's load failed, so its game ended): starting the next game; it is skipped for 30 minutes. See C:\x\server.log."#);
    heard.console(r#"11:39:49 [server] "Alpha" on port 46940: Slayer on Guardian (pid 43)"#);
    assert!(heard.text("plays-game-skipped").starts_with("Slayer on Albatross Battle Sandtrap was skipped at "));
    assert_eq!(ids(&heard.book, 1), ["plays-game-skipped:slayer on albatross battle sandtrap"], "its retries and failed loads are over");
    heard.hear(&skip(SkipKind::SkipEnded, "Slayer on Albatross Battle Sandtrap"));
    assert!(ids(&heard.book, 1).is_empty(), "its name, as the skip's end gives it");
}

#[test]
fn a_game_given_by_its_number_with_no_line_naming_it_is_game_n_of_its_playlist() {
    let mut heard = Heard::new();
    heard.hear(&GameSkip { times: Some(1), ..skip(SkipKind::Retry, "2") });
    assert!(heard.text("plays-game-retried").starts_with("game 2 of its playlist's map failed to load"), "{}", heard.text("plays-game-retried"));
    assert!(heard.text("plays-game-retried").contains("(no reason given)"));
}

#[test]
fn nothing_playable_is_one_warning_for_the_server() {
    let mut heard = Heard::new();
    heard.hear(&skip(SkipKind::NonePlayable, "Slayer on Guardian"));
    heard.hear(&skip(SkipKind::NonePlayable, "Forge on Big"));
    assert_eq!(ids(&heard.book, 1), ["plays-nothing-playable"]);
    assert!(heard.text("plays-nothing-playable").contains("(the last: Forge on Big)"));
}

#[test]
fn a_skip_for_a_while_the_program_says_in_hours_or_seconds_is_read() {
    assert_eq!(skips::skip_seconds("30 minutes"), Some(1800));
    assert_eq!(skips::skip_seconds("2 hours"), Some(7200));
    assert_eq!(skips::skip_seconds("90 s"), Some(90));
    assert_eq!(skips::skip_seconds("a while"), None);
}
