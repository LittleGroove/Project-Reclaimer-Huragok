//! Vergil's findings on Discord (D35, P18; `design/findings.md`): each posted to staff as a ticket with what's behind
//! it and the chat before it, the chat after it added as it's in, the ticket kept on the finding (so its evidence is
//! kept for good), and a finding seen anywhere closing its ticket. Behaviour from ONI RCON's spec,
//! `design/oni-rcon/06`.

use discord::fake;

use crate::world::*;

fn findings_on() -> World {
    World::with(&[("feed.findings.enabled", "true")])
}

#[test]
fn a_finding_is_a_staff_ticket_with_the_chat_before_it_and_the_chat_after_it_added_as_its_in() {
    let mut w = findings_on();
    w.join(ALPHA, 2, "Bravo", &id('b'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.chat(ALPHA, &id('c'), "gg");
    w.advance(2);
    w.chat(ALPHA, &id('b'), "zed is hacking");
    w.advance(3);
    let ticket = w.count("SELECT ticket FROM findings WHERE id = 1");
    let card = w.card(ticket);
    assert_eq!(card.channel, fake::STAFF);
    let text = fake::Fake::text_of(&card);
    assert!(text.contains("**Bravo** `bbbbbbbb` [Alpha] says **Zed** `cccccccc` [Alpha] is cheating (finding 1)"), "{text}");
    assert!(text.contains("The chat before it") && text.contains("Zed: gg") && text.contains("**Bravo: zed is hacking**"), "{text}");
    assert!(text.contains("Read the chat around it before acting"), "{text}");
    // The 2 minutes after it: on its ticket too, kept with it for good
    w.chat(ALPHA, &id('c'), "lol no");
    w.advance(125);
    let text = fake::Fake::text_of(&w.card(ticket));
    assert!(text.contains("The chat in the 2 minutes after it (1 line)") && text.contains("Zed: lol no (3 s after)"), "{text}");
    // Seen in the window: its ticket closed, saying who
    let clock = w.clock();
    let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    assert!(w.vergil.request(&cx, vergil::Ask::ClearFindings { what: "1".into() }, "").ok);
    w.settle_vergil();
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "closed");
    assert!(fake::Fake::text_of(&w.card(ticket)).contains("Seen by Host: nothing more needed"));
    w.nothing_refused();
}

#[test]
fn a_finding_seen_before_the_bot_looks_or_made_with_the_feed_off_is_never_posted() {
    let mut w = World::new();
    w.join(ALPHA, 2, "Bravo", &id('b'));
    w.chat(ALPHA, &id('b'), "admin pls");
    w.advance(3);
    assert!(w.posts(fake::STAFF).is_empty(), "the findings feed is off: {:?}", w.posts(fake::STAFF));
    assert_eq!(w.count("SELECT count(*) FROM findings WHERE ticket IS NULL"), 1, "kept, not posted: it goes with chat's 30 days");
    // Switched on: nothing of the past is posted
    w.set("feed.findings.enabled", "true");
    w.advance(3);
    assert!(w.posts(fake::STAFF).is_empty());
}

#[test]
fn a_findings_ticket_closed_in_discord_marks_the_finding_seen_and_a_stale_one_doesnt() {
    // Decided 3 December 2026: both ways, so one press clears it everywhere
    let mut w = findings_on();
    w.join(ALPHA, 2, "Bravo", &id('b'));
    w.join(ALPHA, 3, "Zed", &id('c'));
    w.chat(ALPHA, &id('b'), "zed is hacking");
    w.advance(3);
    let ticket = w.count("SELECT ticket FROM findings WHERE id = 1");
    let card = w.card(ticket);
    let buttons = fake::Fake::buttons_of(&card);
    let close = buttons.iter().find(|b| *b == "close" || *b == "acknowledge").cloned().unwrap_or_else(|| panic!("{buttons:?}"));
    // Someone without a rank changes nothing
    let refused = w.fake.press(fake::PLAYER, &card.id, &format!("huragok:t:{ticket}:{close}"));
    w.interact(refused);
    assert_eq!(w.count("SELECT count(*) FROM findings WHERE seen IS NOT NULL"), 0);
    let pressed = w.fake.press(fake::MOD, &card.id, &format!("huragok:t:{ticket}:{close}"));
    w.interact(pressed);
    w.advance(3);
    assert_eq!(w.ticket(ticket).0, "closed");
    let (seen, by): (Option<i64>, Option<String>) = w.db.conn().query_row("SELECT seen, seen_by FROM findings WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(seen.is_some(), "seen as its ticket closed");
    assert!(by.is_some_and(|by| !by.is_empty() && !by.contains('<')), "by who closed it, by name");
    // Its card says it once: closed by them, never "Seen by" after it as well
    let text = fake::Fake::text_of(&w.card(ticket));
    assert!(!text.contains("nothing more needed"), "{text}");
    // A finding whose ticket goes stale, unseen by anyone, stays unseen
    w.chat(ALPHA, &id('c'), "admin ban bravo please");
    w.advance(3);
    let second = w.count("SELECT ticket FROM findings WHERE id = 2");
    assert!(second > 0 && second != ticket);
    w.jump(8 * 86_400);
    assert_ne!(w.ticket(second).0, "open", "gone stale");
    assert_eq!(w.count("SELECT count(*) FROM findings WHERE id = 2 AND seen IS NULL"), 1);
    w.nothing_refused();
}
