//! The ONI RCON package's commands (`design/commands.md`; behaviour from ONI RCON's spec, `design/oni-rcon/04`, and
//! `12-decisions.md` §3): team moves and `!shuffle` (D32), `!savegame`, `!cancelrestart`, `!sayall` (C3, C4, C8),
//! `!source` (P45), each with its own rank, the host's (the rank review, 3 December 2026); C2, C5, C6, C7 placed and
//! ranked, not built; who may change a command's rank (D47). The fake console answers as Project Reclaimer 0.10.12
//! did on 3 December 2026.

use vergil::rank::Needs;
use vergil::{Ask, Member, Rank};

use crate::world::*;

/// Faculty, an admin and two players on Alpha; a player on Bravo.
fn staffed() -> (World, String, String) {
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    let (fac, admin) = (id('f'), id('a'));
    w.rank(&fac, "Faculty", "faculty");
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Faculty", &fac);
    w.join(ALPHA, 2, "Admin", &admin);
    w.join(ALPHA, 3, "Bravo", &id('b'));
    w.join(BRAVO, 1, "Charlie", &id('c'));
    w.clear();
    (w, fac, admin)
}

fn member(rank: Rank, server: Option<i64>) -> Member {
    Member { member: "3000".into(), name: "Alice".into(), rank, player: None, server }
}

/// The ledger's rows of a kind: (by, reason, ok, reply).
fn rows(w: &World, kind: &str) -> Vec<(String, String, bool, Option<String>)> {
    let mut statement = w.db.conn().prepare("SELECT by_name, reason, ok, reply FROM actions WHERE kind = ?1 ORDER BY id").unwrap();
    statement.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_new_commands_have_the_hosts_ranks_and_source_is_everyones() {
    // The rank review (3 December 2026): !shuffle, !team, !balance moderator; !savegame, !cancelrestart, !sayall
    // admin; what the host gave no rank stays faculty only (D45); P45: `!source` for everyone
    for (name, rank) in [("shuffle", Rank::Moderator), ("team", Rank::Moderator), ("balance", Rank::Moderator), ("savegame", Rank::Admin), ("cancelrestart", Rank::Admin), ("sayall", Rank::Admin)] {
        assert_eq!(vergil::command::any_spec(name).map(|s| s.rank), Some(rank), "{name}");
    }
    for name in ["vpnallow", "vpnrevoke", "checkip", "clearfindings"] {
        let spec = vergil::command::any_spec(name).unwrap_or_else(|| panic!("{name} has its place"));
        assert_eq!(spec.rank, Rank::Faculty, "{name}");
    }
    assert_eq!(vergil::command::find_spec("source").unwrap().rank, Rank::Player);
    let (mut w, fac, admin) = staffed();
    w.chat(ALPHA, &id('b'), "!shuffle");
    assert!(w.told_all(ALPHA, &id('b')).contains("!shuffle is for moderators and up."), "{}", w.told_all(ALPHA, &id('b')));
    w.chat(ALPHA, &id('b'), "!sayall hello");
    assert!(w.told_all(ALPHA, &id('b')).contains("!sayall is for admins and up."), "{}", w.told_all(ALPHA, &id('b')));
    assert!(w.sent_word(ALPHA, "shuffle").is_empty());
    w.chat(ALPHA, &admin, "!shuffle");
    assert_eq!(w.sent_word(ALPHA, "shuffle").len(), 1, "an admin may");
    w.clear();
    // The original's address by default (the licence switch, decided 24 December 2026); a modified Huragok's own
    w.chat(ALPHA, &id('b'), "!source");
    assert_eq!(w.told_all(ALPHA, &id('b')), format!("Huragok runs these servers. Its source: {} (licence AGPL-3.0-or-later).", lore::credits::SOURCE));
    w.setting("", "source.url", r#""https://example.org/huragok""#);
    let settings = vergil::Settings::from_rows(&[("source.url".into(), r#""https://example.org/huragok""#.into())]);
    w.restart(settings);
    w.chat(ALPHA, &id('b'), "!source");
    assert!(w.told_all(ALPHA, &id('b')).contains("Its source: https://example.org/huragok (licence"), "{}", w.told_all(ALPHA, &id('b')));
    // Help lists what each may use; those never typed in game aren't offered here
    w.chat(ALPHA, &fac, "!help");
    let help = w.told_all(ALPHA, &fac);
    assert!(help.contains("!shuffle") && help.contains("!sayall") && help.contains("!source") && help.contains("!balance"), "{help}");
    assert!(!help.contains("!checkip"), "{help}");
}

#[test]
fn shuffle_is_reclaimers_own_on_this_server_on_the_ledger_and_refused_in_its_own_words() {
    let (mut w, fac, _) = staffed();
    w.chat(ALPHA, &fac, "!shuffle");
    assert_eq!(w.sent_to(ALPHA).iter().filter(|l| *l == "shuffle").count(), 1);
    assert_eq!(w.sent_word(ALPHA, "shuffle")[0].by.as_deref(), Some("Faculty"), "sent as whoever typed it");
    assert!(w.told_all(ALPHA, &fac).contains("Shuffling the teams on Alpha."), "{}", w.told_all(ALPHA, &fac));
    assert_eq!(rows(&w, "shuffle"), [("Faculty".into(), String::new(), true, Some("Team shuffle queued.".into()))]);
    assert!(w.sent_word(BRAVO, "shuffle").is_empty(), "this server only");
    // Bravo has one player: 0.10.12 refuses, and they're told why
    let charlie = id('c');
    w.rank(&charlie, "Charlie", "faculty");
    w.chat(BRAVO, &charlie, "!shuffle");
    assert!(w.told_all(BRAVO, &charlie).contains("Couldn't shuffle the teams on Bravo: To shuffle the teams, the game needs teams and at least two players."));
    assert!(!rows(&w, "shuffle")[1].2, "on the ledger as refused");
    // From the window or the terminal: the host, on a server named
    let reply = w.ask(Ask::Shuffle { server: ALPHA });
    assert!(reply.ok && reply.message.contains("Shuffling the teams on Alpha"), "{}", reply.message);
    assert_eq!(rows(&w, "shuffle")[2].0, "Host");
}

#[test]
fn a_team_move_finds_the_player_wherever_theyre_on_and_never_moves_a_higher_rank() {
    let (mut w, fac, admin) = staffed();
    w.chat(ALPHA, &fac, "!team bravo blue");
    let moved = w.sent_word(ALPHA, "team");
    assert_eq!((moved[0].args.clone(), moved[0].by.clone()), (vec![id('b'), "blue".into()], Some("Faculty".into())), "by player ID, never a name");
    assert!(w.told_all(ALPHA, &fac).contains("Moving Bravo"), "{}", w.told_all(ALPHA, &fac));
    assert!(w.told_all(ALPHA, &fac).contains("to Blue team: the game says in chat whether it went."));
    assert_eq!(rows(&w, "team"), [("Faculty".into(), "to Blue team".into(), true, Some("Moving Bravo to Blue team.".into()))]);
    // On another server: moved there
    w.chat(ALPHA, &fac, "!team Charlie Gold");
    assert_eq!(w.sent_word(BRAVO, "team")[0].args, [id('c'), "gold".to_owned()]);
    // What isn't a team, and nobody named
    w.clear();
    w.chat(ALPHA, &fac, "!team bravo teal");
    assert!(w.told_all(ALPHA, &fac).contains("'teal' isn't a team: red, blue, green, orange, purple, gold, brown, pink."));
    w.chat(ALPHA, &fac, "!team blue");
    assert!(w.told_all(ALPHA, &fac).contains("Use: !team <player>"), "{}", w.told_all(ALPHA, &fac));
    assert!(w.sent_word(ALPHA, "team").is_empty());
    // Faculty can be moved by faculty; an admin given the command can't move faculty, but can move themselves
    vergil::Book::new(w.db.conn()).set_command_rank("team", Some(Needs::Rank(Rank::Admin))).unwrap();
    w.chat(ALPHA, &admin, "!team faculty red");
    assert!(w.told_all(ALPHA, &admin).contains("is faculty; you can't do that to them."), "{}", w.told_all(ALPHA, &admin));
    w.chat(ALPHA, &admin, "!team admin red");
    assert_eq!(w.sent_word(ALPHA, "team").len(), 1, "themselves: yes");
    // From the window or the terminal
    let reply = w.ask(Ask::Team { player: "Bravo".into(), team: "PINK".into() });
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(w.sent_word(ALPHA, "team").last().unwrap().args, [id('b'), "pink".to_owned()]);
}

#[test]
fn the_start_of_a_name_moves_lets_through_and_respawns_nobody() {
    // The audit of 7 December 2026, A11: !team, !vpnallow and an admin's !respawn of someone acted on the start of a
    // name, which find keeps for the commands that only lift: `!team bra blue` moved Bravo
    let (mut w, fac, admin) = staffed();
    w.chat(ALPHA, &fac, "!team bra blue");
    assert!(w.sent_word(ALPHA, "team").is_empty(), "{}", w.told_all(ALPHA, &fac));
    assert!(w.told_all(ALPHA, &fac).contains("Did you mean this?"), "offered, never acted on: {}", w.told_all(ALPHA, &fac));
    w.chat(ALPHA, &admin, "!respawn bra");
    assert!(w.sent_word(ALPHA, "team").is_empty(), "{}", w.told_all(ALPHA, &admin));
    let reply = w.ask(Ask::Vpn { allow: true, target: "bra".into(), note: String::new() });
    assert!(!reply.ok, "{}", reply.message);
    assert!(w.sent_word(ALPHA, "vpnallow").is_empty());
    // A revoke only lifts, so the start of the one name on still finds them
    let reply = w.ask(Ask::Vpn { allow: true, target: "Bravo".into(), note: String::new() });
    assert!(reply.ok, "{}", reply.message);
    let reply = w.ask(Ask::Vpn { allow: false, target: "bra".into(), note: String::new() });
    assert!(reply.ok, "{}", reply.message);
}

#[test]
fn a_probationary_moderator_given_team_moves_asks_and_a_dry_run_only_records() {
    let (mut w, _, _) = staffed();
    let pro = id('p');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 5, "Pro", &pro);
    vergil::Book::new(w.db.conn()).set_command_rank("team", Some(Needs::Rank(Rank::Moderator))).unwrap();
    w.clear();
    w.chat(ALPHA, &pro, "!team bravo blue");
    assert!(w.sent_word(ALPHA, "team").is_empty(), "a request a moderator confirms, like every command that names a player");
    assert_eq!(w.count("SELECT COUNT(*) FROM requests"), 1);
    // All of Huragok holding back: on the ledger as a dry run, nothing sent
    let mut dry = World::with(vergil::Settings { all_dry: true, ..vergil::Settings::default() });
    dry.server(ALPHA);
    let fac = id('f');
    dry.rank(&fac, "Faculty", "faculty");
    dry.join(ALPHA, 1, "Faculty", &fac);
    dry.join(ALPHA, 2, "Bravo", &id('b'));
    dry.clear();
    dry.chat(ALPHA, &fac, "!team bravo blue");
    dry.chat(ALPHA, &fac, "!savegame");
    assert!(dry.sent_word(ALPHA, "team").is_empty() && dry.sent_word(ALPHA, "state").is_empty());
    assert_eq!(dry.ledger().iter().map(|r| (r.0.as_str(), r.3)).collect::<Vec<_>>(), [("team", true), ("save", true)]);
    assert!(dry.told_all(ALPHA, &fac).contains("a dry run, only recorded"));
}

#[test]
fn savegame_saves_this_servers_game_and_says_so_once_its_on_disk() {
    let (mut w, fac, _) = staffed();
    w.chat(ALPHA, &fac, "!savegame");
    assert_eq!(w.sent_to(ALPHA).iter().filter(|l| *l == "state save").count(), 1);
    let told = w.told_all(ALPHA, &fac);
    assert!(told.contains("Saving Alpha's game: it answers once it's on disk.") && told.contains("Alpha's game is saved."), "{told}");
    let saved = rows(&w, "save");
    assert_eq!((saved.len(), saved[0].2), (1, true));
    // A server whose console isn't connected: nothing sent, said why
    w.disconnect(BRAVO);
    let charlie = id('c');
    w.rank(&charlie, "Charlie", "faculty");
    let reply = w.discord(&member(Rank::Faculty, Some(BRAVO)), "savegame", "");
    assert!(reply.message.contains("Bravo's console isn't connected now: nothing was sent."), "{}", reply.message);
    assert_eq!(rows(&w, "save").len(), 1);
}

#[test]
fn cancelrestart_asks_the_superintendent_and_restartserver_still_plans_one_after_the_game() {
    // C4: `!restartserver gameover` plans it (it was already there); `!cancelrestart` calls it off
    let (mut w, fac, _) = staffed();
    w.chat(ALPHA, &fac, "!restartserver gameover an update");
    assert!(w.restarts.last().is_some_and(|r| r.after_game && r.server == ALPHA));
    w.chat(ALPHA, &fac, "!cancelrestart");
    assert_eq!(w.called_off, [(ALPHA, "Faculty".to_owned(), Some((ALPHA, fac.clone())))]);
    assert!(w.told_all(ALPHA, &fac).contains("Calling off Alpha's restart, if one is coming."));
    // From Discord, on the server its box names
    let reply = w.discord(&member(Rank::Faculty, Some(BRAVO)), "cancelrestart", "");
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(w.called_off.last().map(|c| (c.0, c.1.as_str(), c.2.is_none())), Some((BRAVO, "Alice", true)));
}

#[test]
fn restartserver_off_is_cancelrestart_its_rank_too() {
    // Decided 3 December 2026: both stay, so either is easy to remember
    let (mut w, _, admin) = staffed();
    w.chat(ALPHA, &admin, "!restartserver gameover an update");
    w.chat(ALPHA, &admin, "!restartserver OFF");
    assert_eq!(w.called_off, [(ALPHA, "Admin".to_owned(), Some((ALPHA, admin.clone())))]);
    assert!(w.told_all(ALPHA, &admin).contains("Calling off Alpha's restart, if one is coming."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.restarts.len(), 1, "nothing restarted");
    // It's !cancelrestart's rank that counts: a moderator given that one, though !restartserver is an admin's
    let moderator = id('m');
    w.rank(&moderator, "Mod", "moderator");
    w.join(ALPHA, 6, "Mod", &moderator);
    vergil::Book::new(w.db.conn()).set_command_rank("cancelrestart", Some(Needs::Rank(Rank::Moderator))).unwrap();
    w.chat(ALPHA, &moderator, "!restartserver off");
    assert_eq!(w.called_off.len(), 2, "{}", w.told_all(ALPHA, &moderator));
    w.chat(ALPHA, &moderator, "!restartserver 5m");
    assert!(w.told_all(ALPHA, &moderator).contains("!restartserver is for admins and up."), "{}", w.told_all(ALPHA, &moderator));
    // From Discord: off in its box
    let reply = w.discord(&member(Rank::Admin, Some(BRAVO)), "restartserver", "off");
    assert!(reply.ok && reply.message.contains("Calling off Bravo's restart"), "{}", reply.message);
    assert_eq!(w.called_off.len(), 3);
}

#[test]
fn sayall_says_it_on_every_server_whose_console_is_connected() {
    let (mut w, fac, _) = staffed();
    w.server(CHARLIE);
    w.disconnect(CHARLIE);
    w.clear();
    w.chat(ALPHA, &fac, "!sayall the servers restart at 4");
    for server in [ALPHA, BRAVO] {
        let said = w.sent_word(server, "say");
        assert_eq!((said[0].args[0].as_str(), said[0].by.as_deref()), ("the servers restart at 4", Some("Faculty")), "{server}");
    }
    assert!(w.sent_word(CHARLIE, "say").is_empty());
    assert!(w.told_all(ALPHA, &fac).contains("Said on 2 servers."));
    assert!(w.has_log("Faculty (faculty) said on every server (2): the servers restart at 4"));
    assert_eq!(w.count("SELECT COUNT(*) FROM actions"), 0, "logged as !say is, not on the ledger");
    w.chat(ALPHA, &fac, "!sayall");
    assert!(w.told_all(ALPHA, &fac).contains("Use: !sayall <text>"));
}

#[test]
fn a_commands_rank_is_changed_under_d47_and_back_to_its_own_default() {
    let (mut w, _, _) = staffed();
    // The host (the local connection) may set anything, `off` included, and `default` takes the row away
    let reply = w.ask(Ask::CommandRank { command: "!shuffle".into(), rank: "admin".into() });
    assert!(reply.ok && reply.message == "!shuffle is for admins and up now (was for moderators and up).", "{}", reply.message);
    let table = {
        let clock = w.clock();
        let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
        w.vergil.command_table(&cx)
    };
    let shuffle = table.iter().find(|r| r.name == "shuffle").unwrap();
    assert!(shuffle.changed && shuffle.needs == Needs::Rank(Rank::Admin) && shuffle.default == Rank::Moderator);
    assert!(table.iter().all(|r| r.later.is_none()), "every command decided is built (E7 built the last, !balance)");
    let reply = w.ask(Ask::CommandRank { command: "balance".into(), rank: "admin".into() });
    assert!(reply.ok, "{}", reply.message);
    let reply = w.ask(Ask::CommandRank { command: "kick".into(), rank: "off".into() });
    assert!(reply.ok, "{}", reply.message);
    let reply = w.ask(Ask::CommandRank { command: "shuffle".into(), rank: "default".into() });
    assert!(reply.ok && reply.message.contains("for moderators and up now"), "{}", reply.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = 'shuffle'"), 0, "its own again: no row");
    let reply = w.ask(Ask::CommandRank { command: "shuffle".into(), rank: "moderator".into() });
    assert!(!reply.ok && reply.message.contains("for moderators and up already"), "{}", reply.message);
    let reply = w.ask(Ask::CommandRank { command: "frobnicate".into(), rank: "admin".into() });
    assert!(!reply.ok && reply.message == "There's no !frobnicate.", "{}", reply.message);
    let reply = w.ask(Ask::CommandRank { command: "kick".into(), rank: "boss".into() });
    assert!(!reply.ok && reply.message.contains("isn't a rank"), "{}", reply.message);
    // In game, the rank set is the one that counts: `kick` is off for everyone
    let admin = id('a');
    w.chat(ALPHA, &admin, "!kick bravo");
    assert!(w.told_all(ALPHA, &admin).contains("!kick is switched off here."));
}

#[test]
fn discords_own_commands_and_buttons_are_rows_of_the_same_table() {
    // Decided 3 December 2026: Discord's own commands join the same table, listed whether the bot runs or not
    let (mut w, _, _) = staffed();
    let table = {
        let clock = w.clock();
        let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &w.files };
        w.vergil.command_table(&cx)
    };
    for key in ["/note", "/flag", "/case", "/ticket", "/ticket-close", "/server-start", "/server-stop", "/server-restart", "/server-calloff", "/server-updates"] {
        let row = table.iter().find(|r| r.name == key).unwrap_or_else(|| panic!("{key}"));
        assert!(row.bot && !row.changed, "{key}");
    }
    let stop = table.iter().find(|r| r.name == "/server-stop").unwrap();
    assert_eq!((stop.default, stop.needs), (Rank::Admin, Needs::Rank(Rank::Admin)));
    let reply = w.ask(Ask::CommandRank { command: "/server-stop".into(), rank: "moderator".into() });
    assert!(reply.ok && reply.message == "/server-stop is for moderators and up now (was for admins and up).", "{}", reply.message);
    assert_eq!(w.count("SELECT COUNT(*) FROM command_ranks WHERE command = '/server-stop' AND rank = 'moderator'"), 1);
    // D47 holds as for any row: faculty from Discord may, below never; only the host switches one off
    let reply = w.ask(Ask::CommandRank { command: "/note".into(), rank: "off".into() });
    assert!(reply.ok, "{}", reply.message);
    assert_eq!(vergil::rank::may_change(Rank::Faculty, "/note", Needs::Off, Needs::Rank(Rank::Moderator)).as_deref(), Some("/note is switched off: only the host changes it."));
    let reply = w.ask(Ask::CommandRank { command: "/frobnicate".into(), rank: "admin".into() });
    assert!(!reply.ok && reply.message == "There's no /frobnicate.", "{}", reply.message);
}
