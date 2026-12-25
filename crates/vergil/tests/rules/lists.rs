//! The word lists and banned names from the game (C5: small commands over the tables), `!strike`, `!strikes` and
//! `!pardonplayer`.

use vergil::time::{DAY, HOUR};
use vergil::{Does, Step, WordRule};

use crate::world::*;

fn staffed() -> (World, String) {
    let mut w = World::new();
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Mute(DAY)), Step::new(2, Does::Ban)]));
    w.server(ALPHA);
    w.server(BRAVO);
    let admin = id('a');
    w.rank(&admin, "Admin", "admin");
    w.join(ALPHA, 1, "Admin", &admin);
    w.join(ALPHA, 4, "Bravo", &id('b'));
    w.clear();
    (w, admin)
}

#[test]
fn banword_adds_words_to_a_list_or_makes_a_new_one() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!banword newword slur");
    assert!(w.told_all(ALPHA, &admin).contains("Added to the slurs list: newword."), "slur finds slurs");
    w.chat(ALPHA, &admin, "!banword badword slurs");
    assert!(w.told_all(ALPHA, &admin).contains("The slurs list catches badword already."));
    w.chat(ALPHA, &admin, "!banword spamword nolist");
    assert!(w.told_all(ALPHA, &admin).contains("There's no list called nolist"), "nothing written");
    w.chat(ALPHA, &admin, "!banword spamword | 1h | 2, 1d | 4 | spam");
    assert!(w.told_all(ALPHA, &admin).contains("The spam list is made, with 1 word: 1st and 2nd: muted for 1 hour; 3rd and 4th: kicked for 1 day; 5th: banned for good."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.count("SELECT count(*) FROM word_rules WHERE name = 'spam'"), 1);
    assert_eq!(w.count("SELECT count(*) FROM word_rule_steps WHERE rule = (SELECT id FROM word_rules WHERE name = 'spam')"), 3);
    // In force at once
    w.chat(ALPHA, &id('b'), "spamword");
    assert!(w.muted_on(ALPHA, &id('b')));
    w.chat(ALPHA, &admin, "!banword x | 0m | | | bad");
    assert!(w.told_all(ALPHA, &admin).contains("Not added: 0m lasts no time"));
}

#[test]
fn unbanword_takes_a_word_off_and_a_list_left_with_none_goes_but_keeps_its_strikes() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &id('b'), "badword");
    w.chat(ALPHA, &admin, "!unbanword badword");
    assert!(w.told_all(ALPHA, &admin).contains("Taken off: badword (slurs)."));
    assert_eq!(w.count("SELECT count(*) FROM word_rules WHERE retired IS NOT NULL"), 1, "retired, never deleted: its strike points at it");
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 1);
    w.clear();
    w.chat(ALPHA, &id('b'), "badword");
    assert!(w.sent_word(ALPHA, "mute").is_empty(), "no longer caught");
    // The strike's list taken off: !pardonplayer still finds it
    w.chat(ALPHA, &admin, "!pardonplayer bravo slurs");
    assert!(w.told_all(ALPHA, &admin).contains("1 strike cleared"), "{}", w.told_all(ALPHA, &admin));
}

#[test]
fn unbanword_takes_off_every_list_it_leaves_with_no_words() {
    // The audit of 7 December 2026, A14: only the first list emptied went; a second was left with no words (a ladder
    // that catches nothing), said as taken off, or, left with only exceptions, the whole edit was refused
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!banword foo | 1h | | | | first");
    w.chat(ALPHA, &admin, "!banword foo | 1d | | | | second");
    w.chat(ALPHA, &admin, "!banword foo | 7d | | | | third");
    w.chat(ALPHA, &admin, "!banword -foobar third");
    w.chat(ALPHA, &admin, "!unbanword foo");
    assert!(w.told_all(ALPHA, &admin).contains("Taken off: foo (first, second, third)."), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.count("SELECT count(*) FROM word_rules WHERE retired IS NULL AND name IN ('first', 'second', 'third')"), 0, "every one gone");
    assert_eq!(w.count("SELECT count(*) FROM word_rules WHERE name = 'slurs'"), 1, "a list keeping words stays");
}

#[test]
fn changebanword_gives_new_steps_and_rules_lists_every_list_with_its_words() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!changebanword badword | 1h 1d | | 3");
    assert!(w.told_all(ALPHA, &admin).contains("The slurs list now: 1st: muted for 1 hour; 2nd and 3rd: muted for 1 day; 4th: banned for good."), "{}", w.told_all(ALPHA, &admin));
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &mo, "!rules");
    assert!(w.told_all(ALPHA, &mo).contains("slurs (1 words): 1st: muted for 1 hour"));
    w.chat(ALPHA, &mo, "!rules slurs");
    assert!(w.told_all(ALPHA, &mo).contains("Words: badword"));
    w.chat(ALPHA, &mo, "!banword x slurs");
    assert!(w.told_all(ALPHA, &mo).contains("!banword is for admins and up."));
}

#[test]
fn banname_bans_a_players_name_or_a_name_itself_kicks_them_and_unbanname_lifts_it() {
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!banname bravo");
    assert!(w.told_all(ALPHA, &admin).contains("The name Bravo is banned"));
    assert!(!w.on(ALPHA, &id('b')), "kicked now");
    assert_eq!(w.count("SELECT count(*) FROM banned_names"), 1);
    w.chat(ALPHA, &admin, "!banname 9");
    assert!(w.told_all(ALPHA, &admin).contains("9 isn't a name to ban"), "a bare number is refused");
    w.chat(ALPHA, &admin, "!banname *lic*");
    w.clear();
    w.join(ALPHA, 6, "Alice", &id('c'));
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 1, "stars lift the ends: *lic* catches Alice");
    w.chat(ALPHA, &admin, "!bannames");
    assert!(w.told_all(ALPHA, &admin).contains("*lic* (@1)"));
    w.chat(ALPHA, &admin, "!unbanname @1");
    assert!(w.told_all(ALPHA, &admin).contains("The name *lic* isn't banned any more."));
    w.chat(ALPHA, &admin, "!unbanname bravo");
    assert_eq!(w.count("SELECT count(*) FROM banned_names"), 0);
}

#[test]
fn a_banned_name_never_kicks_someone_the_caller_cant_act_on_nor_an_exempt_rank() {
    // The audit of 7 December 2026, A3: everyone on whose name a banned name caught was kicked at once, whatever their
    // rank: an admin's !banname Fran kicked faculty "Fran Smith"
    let (mut w, admin) = staffed();
    let (fran, frank, fred) = (id('c'), id('e'), id('9'));
    w.rank(&fran, "Fran Smith", "faculty");
    w.rank(&frank, "Fran Jones", "moderator");
    w.join(ALPHA, 5, "Fran Smith", &fran);
    w.join(BRAVO, 6, "Fran Jones", &frank);
    w.join(BRAVO, 7, "Fran", &fred);
    w.clear();
    w.chat(ALPHA, &admin, "!banname Fran");
    let told = w.told_all(ALPHA, &admin);
    assert!(told.contains("The name Fran is banned"), "{told}");
    assert!(told.contains("Left on, for their rank: Fran Smith"), "{told}");
    assert!(w.on(ALPHA, &fran), "faculty: above an admin");
    assert!(!w.on(BRAVO, &frank), "a moderator is below an admin, and not exempt: kicked");
    assert!(!w.on(BRAVO, &fred), "the player called Fran: kicked");
    // An exempt rank is never name-kicked, as at a join: the host's own machine may act on faculty, but not this way
    w.clear();
    let reply = w.ask(vergil::Ask::NameBan { name: "Smith".into(), note: String::new() });
    assert!(reply.ok && reply.message.contains("Left on, for their rank: Fran Smith"), "{}", reply.message);
    assert!(w.on(ALPHA, &fran) && w.sent_word(ALPHA, "kick").is_empty(), "{:?}", w.sent_to(ALPHA));
}

#[test]
fn strike_name_bans_the_name_and_a_report_only_list_takes_no_strike() {
    let (mut w, admin) = staffed();
    w.rule(WordRule::new(5, "trashtalk").with_words(["noob"]).reporting());
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &mo, "!strike bravo trashtalk");
    assert!(w.told_all(ALPHA, &mo).contains("The trashtalk list only reports"));
    // A name banned by strike takes !banname's rank, an admin's by default (decided 22 December 2026): a
    // moderator's is refused, an admin's bans it
    w.chat(ALPHA, &mo, "!strike bravo name");
    assert!(w.told_all(ALPHA, &mo).contains("A strike on a name bans it: !banname is for admins and up."), "{}", w.told_all(ALPHA, &mo));
    assert_eq!(w.count("SELECT count(*) FROM banned_names"), 0);
    w.chat(ALPHA, &admin, "!strike bravo name");
    assert_eq!(w.count("SELECT count(*) FROM banned_names WHERE name = 'Bravo'"), 1);
    // A probationary moderator's is a request for an admin
    let pro = id('e');
    w.rank(&pro, "Pro", "probationary");
    w.join(ALPHA, 6, "Pro", &pro);
    w.join(ALPHA, 7, "Charlie", &id('c'));
    w.chat(ALPHA, &pro, "!strike charlie name");
    assert!(w.told_all(ALPHA, &pro).contains("It waits for an admin to confirm it."), "{}", w.told_all(ALPHA, &pro));
}

#[test]
fn strike_strikes_and_pardonplayer_clears_them_and_lifts_only_what_vergil_gave() {
    let (mut w, admin) = staffed();
    let bravo = id('b');
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &mo, "!strike bravo slurs said it in voice");
    assert!(w.muted_on(ALPHA, &bravo));
    let mute = &w.sent_word(ALPHA, "mute")[0];
    assert!(mute.args[2].starts_with("[o_O] KEEP IT CLEAN! Mod gave you a strike (slurs, strike 1 of 1): muted for 1 day on every server (said it in voice)."), "{:?}", mute.args);
    w.chat(ALPHA, &bravo, "!strikes");
    assert!(w.told_all(ALPHA, &bravo).contains("slurs: strike 1 of 1, next: banned for good"), "{}", w.told_all(ALPHA, &bravo));
    w.chat(ALPHA, &bravo, "!strikes mod");
    assert!(w.told_all(ALPHA, &bravo).contains("You can only see your own strikes"));
    w.chat(ALPHA, &admin, "!pardonplayer bravo slurz");
    assert!(w.told_all(ALPHA, &admin).contains("There's no list called slurz: did you mean slurs?"), "a word that isn't a list is refused");
    w.chat(ALPHA, &admin, "!pardonplayer bravo all");
    assert!(w.told_all(ALPHA, &admin).contains("1 strike cleared, and their mute lifted on every server"), "{}", w.told_all(ALPHA, &admin));
    assert!(!w.muted_on(ALPHA, &bravo));
    // Banned by the ladder, and by an admin too: clearing the strikes leaves the admin's ban
    w.chat(ALPHA, &mo, "!strike bravo slurs");
    w.chat(ALPHA, &mo, &format!("!strike {bravo} slurs"));
    w.chat(ALPHA, &admin, "!confirm 1");
    assert!(w.banned_on(BRAVO, &bravo), "the second strike bans (an admin confirmed it)");
    w.chat(ALPHA, &admin, &format!("!pardonplayer {bravo}"));
    assert!(!w.banned_on(BRAVO, &bravo), "nobody else banned them: the ban comes off");
    w.chat(ALPHA, &admin, &format!("!ban {bravo} cheating"));
    w.chat(ALPHA, &mo, &format!("!strike {bravo} slurs"));
    w.chat(ALPHA, &admin, &format!("!pardonplayer {bravo}"));
    assert!(w.banned_on(BRAVO, &bravo), "someone else's ban stands (`automod.py:1782`)");
    let _ = HOUR;
}

#[test]
fn a_plain_kick_is_let_back_with_pardon_by_pardonplayer_and_by_pardon_beside_a_timed_one() {
    // The audit of 7 December 2026, A10: a plain kick is the server's own kick block, which unban doesn't lift: clearing
    // a strike whose step was a plain kick sent unban alone, and so did !pardon with a plain and a timed kick in force
    let (mut w, admin) = staffed();
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::Kick(None))]));
    let bravo = id('b');
    w.chat(ALPHA, &bravo, "badword");
    assert!(!w.on(ALPHA, &bravo), "kicked");
    w.clear();
    w.chat(ALPHA, &admin, "!pardonplayer bravo");
    assert!(w.told_all(ALPHA, &admin).contains("1 strike cleared, and their kick lifted on every server"), "{}", w.told_all(ALPHA, &admin));
    assert_eq!(w.sent_word(ALPHA, "pardon").len(), 1, "{:?}", w.sent_to(ALPHA));
    assert!(w.sent_word(ALPHA, "unban").is_empty(), "nothing of theirs was a ban");
    assert_eq!(w.count("SELECT count(*) FROM standing WHERE kind = 'kick' AND lifted IS NULL"), 0);
    // A plain kick and a timed one both in force: !pardon sends both lifts
    w.join(ALPHA, 4, "Bravo", &bravo);
    w.chat(ALPHA, &admin, "!kick bravo");
    w.chat(ALPHA, &admin, &format!("!kick {bravo} 1h"));
    w.clear();
    w.chat(ALPHA, &admin, &format!("!pardon {bravo}"));
    assert!(w.told_all(ALPHA, &admin).contains("is let back on every server"), "{}", w.told_all(ALPHA, &admin));
    let sent = w.sent_to(ALPHA);
    assert!(sent.contains(&format!("unban {bravo}")) && sent.contains(&format!("pardon {bravo}")), "{sent:?}");
}

#[test]
fn pardonplayer_lifts_a_kick_then_mute_strikes_mute_too() {
    // The audit of 7 December 2026, A2: a "kick, then mute" step records its mute as a case of its own, and clearing
    // the strike lifted only the kick's case's mutes: the mute waited for them, and silenced them on their return
    let (mut w, admin) = staffed();
    let bravo = id('b');
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([Step::new(1, Does::KickThenMute { kick: Some(HOUR), mute: Some(DAY) })]));
    w.chat(ALPHA, &bravo, "badword");
    assert!(w.banned_on(ALPHA, &bravo), "kicked for an hour (the server's timed ban)");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL"), 1, "a mute that starts once the kick ends");
    // An admin's own mute of theirs, waiting too, isn't the strike's
    w.chat(ALPHA, &admin, &format!("!mute {bravo} 1h spam"));
    w.chat(ALPHA, &admin, "!pardonplayer bravo");
    assert!(w.told_all(ALPHA, &admin).contains("1 strike cleared, and their mute and ban lifted on every server"), "{}", w.told_all(ALPHA, &admin));
    assert!(!w.banned_on(ALPHA, &bravo), "the kick is lifted");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL"), 1, "the strike's mute lifted, the admin's left");
    assert_eq!(w.count("SELECT count(*) FROM mutes WHERE lifted IS NULL AND by_name = 'Admin'"), 1);
}

#[test]
fn a_ladder_is_typed_mutes_then_shadow_mutes_then_kicks_then_the_ban_and_the_old_parts_still_read() {
    // Decided 3 December 2026: the automatic ladder becomes mute, shadow mute, kick, ban
    let (mut w, admin) = staffed();
    w.chat(ALPHA, &admin, "!banword spamword | 1d | 1h | 1h | 3 | spam");
    assert!(
        w.told_all(ALPHA, &admin).contains("The spam list is made, with 1 word: 1st: muted for 1 day; 2nd: shadow-muted for 1 hour; 3rd: kicked for 1 hour; 4th: banned for good."),
        "{}",
        w.told_all(ALPHA, &admin)
    );
    w.clear();
    w.chat(ALPHA, &admin, "!changebanword spam | 1h | 2d | | 2");
    assert!(w.told_all(ALPHA, &admin).contains("The spam list now: 1st: muted for 1 hour; 2nd: shadow-muted for 2 days; 3rd: banned for good."), "{}", w.told_all(ALPHA, &admin));
    // The parts of before, with no shadow mutes, read as they did
    w.clear();
    w.chat(ALPHA, &admin, "!changebanword spam | 1h | | 2");
    assert!(w.told_all(ALPHA, &admin).contains("The spam list now: 1st and 2nd: muted for 1 hour; 3rd: banned for good."), "{}", w.told_all(ALPHA, &admin));
    w.clear();
    w.chat(ALPHA, &admin, "!banword x | 1d | 2 | | | bad");
    assert!(w.told_all(ALPHA, &admin).contains("Not added: a count of strikes before the shadow mutes needs their times after it"), "{}", w.told_all(ALPHA, &admin));
}

#[test]
fn an_absurd_time_or_count_is_refused_or_held_never_overflowing() {
    // The audit of 7 December 2026, A13: a time was bounded only by what an i64 holds, and every end is now plus it (a
    // panic in a debug build, an end in the past in release); a ladder's counts were added to up to u32's end
    let (mut w, admin) = staffed();
    let mo = id('d');
    w.rank(&mo, "Mod", "moderator");
    w.join(ALPHA, 3, "Mod", &mo);
    w.chat(ALPHA, &mo, "!mute bravo 9223372036854775000s");
    assert!(w.told_all(ALPHA, &mo).contains("longer than anything can be kept (100 years at most)"), "{}", w.told_all(ALPHA, &mo));
    w.chat(ALPHA, &mo, "!novote bravo 9223372036854775000s");
    w.chat(ALPHA, &admin, "!ban bravo 9223372036854775000s");
    assert_eq!(w.count("SELECT count(*) FROM actions"), 0, "nothing done");
    assert_eq!(w.count("SELECT count(*) FROM no_votes"), 0);
    w.chat(ALPHA, &admin, "!banword someword | | | | 4294967295 | huge");
    assert!(w.told_all(ALPHA, &admin).contains("The huge list is made"), "{}", w.told_all(ALPHA, &admin));
}
