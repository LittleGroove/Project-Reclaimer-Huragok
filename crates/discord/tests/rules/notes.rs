//! Notes and flags: staff's own words on a player, shown on their cards and their case, a flag from the host's list
//! (one not on it refused), taken off again, each change on the audit feed. The Python version's
//! test_notes_and_flags.py.

use discord::fake;

use crate::world::*;

#[test]
fn a_note_and_a_flag_from_the_list_go_on_the_player_one_off_the_list_is_refused_and_each_change_is_audited() {
    let mut w = World::with(&[("notes.enabled", "true"), ("commands.enabled", "true"), ("feed.audit.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let value = id('b');
    let noted = w.fake.slash(fake::MOD, "note", Some("add"), &[("player", &value), ("text", "spawn camps on Guardian")]);
    let noted = w.interact(noted);
    assert!(w.fake.answer_text(&noted).starts_with("Noted on"), "{}", w.fake.answer_text(&noted));
    let value = id('b');
    let off_list = w.fake.slash(fake::MOD, "flag", Some("set"), &[("player", &value), ("flag", "cheater")]);
    let off_list = w.interact(off_list);
    assert!(w.fake.answer_text(&off_list).contains("There's no flag called cheater"), "{}", w.fake.answer_text(&off_list));
    assert_eq!(w.count("SELECT COUNT(*) FROM flags"), 0);
    let value = id('b');
    let flagged = w.fake.slash(fake::MOD, "flag", Some("set"), &[("player", &value), ("flag", "Watch"), ("why", "smurf")]);
    let flagged = w.interact(flagged);
    assert!(w.fake.answer_text(&flagged).starts_with("Flagged"), "{}", w.fake.answer_text(&flagged));
    assert_eq!(w.count("SELECT COUNT(*) FROM flags WHERE flag = 'watch' AND why = 'smurf'"), 1);
    let value = id('b');
    let cleared = w.fake.slash(fake::MOD, "flag", Some("clear"), &[("player", &value), ("flag", "watch")]);
    w.interact(cleared);
    assert_eq!(w.count("SELECT COUNT(*) FROM flags"), 0, "taken off");
    let stranger = w.fake.slash(fake::PLAYER, "note", Some("add"), &[("player", &id('b')), ("text", "x")]);
    let stranger = w.interact(stranger);
    assert!(w.fake.answer_text(&stranger).contains("for staff"));
    w.advance(3);
    let audit = w.posts(fake::LOGS).join("\n");
    assert!(audit.contains("**watch**"), "set and cleared, on the audit feed: {audit}");
    w.nothing_refused();
}

#[test]
fn discords_own_commands_and_buttons_take_their_rows_of_the_commands_ranks() {
    // Decided 3 December 2026: Discord's own join the same table; each has its own row, today's gate its default
    use vergil::rank::Needs;
    use vergil::Rank;
    let mut w = World::with(&[("notes.enabled", "true"), ("commands.enabled", "true"), ("feed.vergil.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let set = |w: &World, key: &str, needs: Option<Needs>| vergil::Book::new(w.db.conn()).set_command_rank(key, needs).unwrap();
    // Its defaults: what they were
    let noted = w.fake.slash(fake::PROBATION, "note", Some("add"), &[("player", &id('b')), ("text", "spawn camps")]);
    let noted = w.interact(noted);
    assert!(w.fake.answer_text(&noted).starts_with("Noted on"), "{}", w.fake.answer_text(&noted));
    let flag = w.fake.slash(fake::PROBATION, "flag", Some("set"), &[("player", &id('b')), ("flag", "watch")]);
    let flag = w.interact(flag);
    assert_eq!(w.fake.answer_text(&flag), "That takes a moderator.", "a probationary moderator looks and adds, never takes away");
    // /note given to moderators and up; /case switched off (the host's)
    set(&w, "/note", Some(Needs::Rank(Rank::Moderator)));
    set(&w, "/case", Some(Needs::Off));
    let refused = w.fake.slash(fake::PROBATION, "note", Some("add"), &[("player", &id('b')), ("text", "again")]);
    let refused = w.interact(refused);
    assert_eq!(w.fake.answer_text(&refused), "/note is for moderators and up here.");
    let case = w.fake.slash(fake::ADMIN, "case", None, &[("number", "1")]);
    let case = w.interact(case);
    assert_eq!(w.fake.answer_text(&case), "/case is switched off here.");
    // /flag given to admins: setting one takes an admin now, not a moderator
    set(&w, "/flag", Some(Needs::Rank(Rank::Admin)));
    let flag = w.fake.slash(fake::MOD, "flag", Some("set"), &[("player", &id('b')), ("flag", "watch")]);
    let flag = w.interact(flag);
    assert_eq!(w.fake.answer_text(&flag), "/flag is for admins and up here.");
    // A ticket card's close: /ticket-close given to admins
    set(&w, "/ticket-close", Some(Needs::Rank(Rank::Admin)));
    let clock = w.clock();
    let book = vergil::Book::new(w.db.conn());
    let key = book.player_key(&id('b'), "Bravo", clock.wall).unwrap();
    let heard = book.open_ticket("vergil-heard", Some(key), Some(ALPHA), "heard:x", "{}", "Bravo: x", clock.wall).unwrap();
    w.advance(3);
    let card = w.card(heard);
    let close = fake::Fake::buttons_of(&card).into_iter().find(|b| b == "acknowledge" || b == "close").unwrap();
    let by_mod = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{heard}:{close}"));
    let by_mod = w.interact(by_mod);
    assert_eq!(w.fake.answer_text(&by_mod), "Closing tickets is for admins and up.");
    assert_ne!(w.ticket(heard).0, "closed");
    let by_admin = w.fake.press(fake::ADMIN, &card.id, &format!("huragok:t:{heard}:{close}"));
    w.interact(by_admin);
    w.advance(3);
    assert_eq!(w.ticket(heard).0, "closed");
    // The server card: each button its own row; a moderator given Stop sees Stop and may press it, never Restart
    set(&w, "/server-stop", Some(Needs::Rank(Rank::Moderator)));
    let card = w.fake.slash(fake::MOD, "server", None, &[("server", "Alpha")]);
    let card = w.interact(card);
    let labels: Vec<String> = w.fake.answer_to(&card).unwrap()["data"]["components"][0]["components"].as_array().unwrap().iter().map(|b| b["label"].as_str().unwrap().to_owned()).collect();
    assert_eq!(labels, ["Stop", "Check for updates", "Refresh"]);
    let restart = w.fake.press_answer(fake::MOD, &format!("huragok:power:{ALPHA}:restart:yes"), &[]);
    let restart = w.interact(restart);
    assert_eq!(w.fake.answer_text(&restart), "Restart: /server-restart is for admins and up here.");
    let stop = w.fake.press_answer(fake::MOD, &format!("huragok:power:{ALPHA}:stop:yes"), &[]);
    w.interact(stop);
    w.advance(2);
    assert_eq!(w.powered.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["stop"]);
    w.nothing_refused();
}

/// A ticket card's Add note form is checked again as it's sent: from someone with no rank (a form made up by hand,
/// or a moderator whose role was taken while it was open) it writes nothing; from staff it writes the note (audit
/// 2026-12-07, C9).
#[test]
fn a_cards_note_form_is_checked_as_its_sent() {
    let mut w = World::with(&[("feed.moderation.enabled", "true"), ("commands.enabled", "true"), ("notes.enabled", "true")]);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    let opened = w.fake.slash(fake::MOD, "ticket", None, &[("player", &id('b'))]);
    w.interact(opened);
    w.advance(2);
    let ticket: i64 = w.count("SELECT MAX(id) FROM tickets");
    let card = w.card(ticket);
    let planted = w.fake.submit(fake::PLAYER, &format!("huragok:f:{ticket}:note"), &[("note", "planted by a player")], Some(&card.id));
    let planted = w.interact(planted);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM notes WHERE text = 'planted by a player'"), 0, "a player wrote a staff note");
    assert!(w.fake.answer_text(&planted).contains("for staff"), "{}", w.fake.answer_text(&planted));
    let card = w.card(ticket);
    let written = w.fake.submit(fake::MOD, &format!("huragok:f:{ticket}:note"), &[("note", "seen teamkilling twice")], Some(&card.id));
    w.interact(written);
    w.advance(3);
    assert_eq!(w.count("SELECT COUNT(*) FROM notes WHERE text = 'seen teamkilling twice'"), 1, "staff's note kept");
    w.nothing_refused();
}
