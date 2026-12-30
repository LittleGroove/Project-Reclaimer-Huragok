//! Event rules' bots and panels (`design/event-rules-bots-panels.md`, built 29 December 2026), through Vergil with its
//! test console answering as Project Reclaimer 0.10.15 was seen to: `bot_join` and `bot_leave` with the bot's name, ID
//! and why it left, never a player; a bot's chat line never moderation's nor a chat rule's; the `panel` steps (labels
//! only, placeholders filled, the server's limits said in the run); `panel_press` read from the shape assumed from the
//! docs (to be confirmed in a session with the host); each behind the version guard; and a poll that waits its turn,
//! queued, not failed.

use serde_json::json;
use vergil::event_rules::{EventRule, Names, lines};
use vergil::{Book, Does, Step as WordStep, WordRule};

use crate::world::*;

/// A rule kept and switched on, then read again by Vergil.
fn keep_on(w: &mut World, rule: EventRule) -> i64 {
    let book = Book::new(w.db.conn());
    let id = book.save_event_rule(&rule, "Host", w.now()).unwrap().unwrap_or_else(|why| panic!("{why}"));
    book.set_event_rule_on(id, true, "Host", w.now()).unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    w.vergil.reload(&cx);
    id
}

/// A rule from its lines: WHEN, ONLY IF and THEN.
fn rule_of(when: &str, only_if: &str, then: &str) -> EventRule {
    let names = Names::default();
    let (steps, otherwise) = lines::then_and_otherwise(then, &names).unwrap_or_else(|why| panic!("{then}: {why}"));
    let mut rule = EventRule::new("Rule", lines::trigger(when).unwrap_or_else(|why| panic!("{when}: {why}")), steps);
    rule.only_if = lines::conditions(only_if, &names).unwrap();
    rule.otherwise = otherwise;
    rule.cooldown = 0;
    rule
}

/// Why a rule from these lines isn't kept, or none.
fn refused(w: &World, when: &str, only_if: &str, then: &str) -> Option<String> {
    let names = Names::default();
    let (steps, _) = lines::then_and_otherwise(then, &names).unwrap();
    let mut rule = EventRule::new("Rule", lines::trigger(when).unwrap(), steps);
    rule.only_if = lines::conditions(only_if, &names).unwrap();
    Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().err()
}

/// Each run of a rule's result, oldest first.
fn results(w: &World, rule: i64) -> Vec<String> {
    let mut s = w.db.conn().prepare("SELECT result FROM event_rule_runs WHERE rule = ?1 ORDER BY id").unwrap();
    s.query_map([rule], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// Alpha up on 0.10.15, the version bots and panels were checked on.
fn checked_world() -> World {
    let mut w = World::new();
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.15"));
    w
}

/// The panel commands sent to Alpha, as `panel show news …`, each argument apart.
fn panels_sent(w: &World) -> Vec<Vec<String>> {
    w.sent_word(ALPHA, "panel").into_iter().map(|l| l.args).collect()
}

// ---- bots ---------------------------------------------------------------------------------------------------------

#[test]
fn a_bots_join_and_leave_fire_their_rules_with_its_name_its_id_and_why_it_left() {
    let mut w = checked_world();
    keep_on(&mut w, rule_of("bot_join", "", "say: {bot} joined the chat ({bot_id})"));
    keep_on(&mut w, rule_of("bot_leave dj1", "", "say: {bot} {reason}"));
    let dj = id('d');
    w.event(ALPHA, "bot_join", json!({"id": dj, "name": "DJ1"}));
    // As 0.10.15 gave them: kicked, banned, its role taken, and none when it quit or went quiet
    for reason in [json!("kick"), json!("ban"), json!("This bot's ID holds no role with bots.run on this server."), json!(null)] {
        let mut data = json!({"id": dj, "name": "DJ1"});
        if !reason.is_null() {
            data["reason"] = reason;
        }
        w.event(ALPHA, "bot_leave", data);
    }
    w.event(ALPHA, "bot_leave", json!({"id": id('e'), "name": "DJ2", "reason": "kick"}));
    assert_eq!(w.said(ALPHA), [format!("DJ1 joined the chat ({dj})"), "DJ1 kicked".to_owned(), "DJ1 banned".to_owned(), "DJ1 lost its role".to_owned(), "DJ1 left".to_owned()], "DJ2's leave isn't DJ1's");
    let run = w.db.conn().query_row("SELECT player FROM event_rule_runs ORDER BY id LIMIT 1", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(run, "", "a bot's run has no player");
}

#[test]
fn a_bots_rule_takes_no_step_or_condition_for_a_player() {
    let w = checked_world();
    for then in [
        "kick: no",
        "kick_for 10m: no",
        "mute text 1m: no",
        "tell_player: hi",
        "move_player blue",
        "note: a bot",
        "dm: hi",
        "start_vote kick",
        "mark bots player",
        "count joins player +1",
    ] {
        for when in ["bot_join", "bot_leave DJ1"] {
            let why = refused(&w, when, "", then).unwrap_or_else(|| panic!("{when} / {then}: kept"));
            assert!(why.ends_with("(a bot isn't a player)"), "{when} / {then}: {why}");
        }
    }
    let why = refused(&w, "bot_join", "name_is DJ1", "say: hi").unwrap();
    assert!(why.contains("a bot_join trigger has no player (a bot isn't a player)"), "{why}");
    // What needs no player stays
    for then in ["say: {bot} is here", "post 123456789012345678: {bot} joined", "count bots all +1", "poll 30: Music? || Yes || No", "panel dj: {bot} plays"] {
        assert_eq!(refused(&w, "bot_join", "", then), None, "{then}");
    }
}

#[test]
fn a_bots_triggers_are_read_only_on_a_version_they_were_checked_on() {
    let mut w = World::new();
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.16"));
    let rule = keep_on(&mut w, rule_of("bot_join", "", "say: {bot} joined"));
    w.event(ALPHA, "bot_join", json!({"id": id('d'), "name": "DJ1"}));
    w.event(ALPHA, "bot_join", json!({"id": id('d'), "name": "DJ1"}));
    assert!(w.said(ALPHA).is_empty() && results(&w, rule).is_empty(), "never read blind");
    let said: Vec<&String> = w.logs.iter().filter(|l| l.starts_with("bot_join isn't read on Alpha")).collect();
    assert_eq!(said.len(), 1, "said once: {:?}", w.logs);
    assert!(said[0].contains("checked on Project Reclaimer 0.10.15, and Alpha runs 0.10.16"), "{}", said[0]);
    w.version(ALPHA, None);
    w.event(ALPHA, "bot_join", json!({"id": id('d'), "name": "DJ1"}));
    assert!(w.said(ALPHA).is_empty() && w.has_log("bot_join isn't read on Alpha yet: its Project Reclaimer version isn't known"));
    w.version(ALPHA, Some("0.10.15"));
    w.event(ALPHA, "bot_join", json!({"id": id('d'), "name": "DJ1"}));
    assert_eq!(w.said(ALPHA), ["DJ1 joined"]);
}

/// A bot's line in chat has no `id` and a null `team` (seen on 0.10.15, `design/event-rules-bots-panels.md` Q3), and its
/// name no `[BOT]`: moderation never strikes it, nothing is found in it, it's kept in no chat history, and no chat rule
/// fires on it. A player's same line does all of that.
#[test]
fn a_bots_chat_line_is_never_moderations_and_fires_no_chat_rule() {
    let mut w = checked_world();
    w.rule(WordRule::new(1, "slurs").with_words(["badword"]).with_steps([WordStep::new(1, Does::Mute(3600))]));
    let gg = keep_on(&mut w, rule_of("chat gg", "", "say: gg back"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.clear();
    let lines = ["badword gg", "admin pls"];
    for line in lines {
        w.event(ALPHA, "chat", json!({"channel": "all", "name": "DJ1", "team": null, "text": line}));
        w.advance(5);
    }
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 0, "no strike");
    assert!(w.sent_word(ALPHA, "mute").is_empty() && w.sent_word(ALPHA, "kick").is_empty() && w.sent_word(ALPHA, "say").is_empty(), "nothing done: {:?}", w.sent_to(ALPHA));
    assert!(Book::new(w.db.conn()).findings(10).unwrap().is_empty(), "no finding");
    assert_eq!(w.count("SELECT count(*) FROM chat"), 0, "kept in no chat history");
    assert!(results(&w, gg).is_empty(), "no chat rule fired");
    // A player's same lines: a strike, a finding, the lines kept, the chat rule fired
    for line in lines {
        w.chat(ALPHA, &id('a'), line);
        w.advance(5);
    }
    assert_eq!(w.count("SELECT count(*) FROM strikes"), 1);
    assert!(!Book::new(w.db.conn()).findings(10).unwrap().is_empty(), "a player's call for staff is found");
    assert_eq!(w.count("SELECT count(*) FROM chat"), 2);
    assert_eq!(results(&w, gg).len(), 1);
}

// ---- panels -------------------------------------------------------------------------------------------------------

#[test]
fn a_panel_shows_its_parts_filled_its_buttons_labels_only_and_it_doesnt_start_off() {
    let mut w = checked_world();
    let rule = rule_of(
        "join",
        "",
        "count votes all +140\npanel news side #33aaff 30s progress {count:votes}: Hi {player} || {players} on {server} || buttons: Yes, {player}",
    );
    let made = Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    assert!(Book::new(w.db.conn()).event_rules().unwrap().0.iter().find(|r| r.id == made).unwrap().on, "tier B: it starts on");
    Book::new(w.db.conn()).remove_event_rule(made).unwrap();
    let id_rule = keep_on(&mut w, rule);
    // A name with a `=` in it: a placeholder never makes a label a command
    w.join(ALPHA, 1, "A=say hi", &id('a'));
    assert_eq!(
        panels_sent(&w),
        [["show", "news", "Hi A=say hi", "line:1 on Alpha", "button:Yes", "button:A-say hi", "progress:100", "slot:side", "color:#33aaff", "timeout:30s"]],
        "the counter's 140 clamped to 100"
    );
    assert!(panels_sent(&w).iter().flatten().filter(|a| a.starts_with("button:")).all(|a| !a.contains('=')), "labels only");
    assert!(results(&w, id_rule)[0].contains("show the panel news on Alpha: done (Panel news shows.)"), "{:?}", results(&w, id_rule));
    assert_eq!(w.consoles[&ALPHA].panels[0].buttons, ["Yes", "A-say hi"]);
    // A label typed with a `=` is refused as the rule is kept, in every editor's lines
    assert!(lines::step("panel news: T || buttons: Kick=kick x", &Names::default()).unwrap_err().contains("as a command"));
}

#[test]
fn a_fifth_panel_is_refused_in_the_servers_words_and_one_is_changed_and_hidden() {
    let mut w = checked_world();
    let shows = keep_on(&mut w, rule_of("chat show", "", "panel p1: One\npanel p2: Two\npanel p3: Three\npanel p4: Four\npanel p5: Five"));
    let change = keep_on(&mut w, rule_of("chat change", "", "panel_update p1 progress 40: new line\npanel_update zz progress 1"));
    let hide = keep_on(&mut w, rule_of("chat hide", "", "panel_hide p2\npanel_hide p2"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.chat(ALPHA, &id('a'), "show");
    let shown = &results(&w, shows)[0];
    assert!(shown.contains("show the panel p4 on Alpha: done (Panel p4 shows.)"), "{shown}");
    assert!(shown.contains("show the panel p5 on Alpha: refused (4 panels show already: hide one first.)"), "the server's limit, in its words: {shown}");
    w.chat(ALPHA, &id('a'), "change");
    let changed = &results(&w, change)[0];
    assert!(changed.contains("change the panel p1 on Alpha: done (Panel p1 changed.)") && changed.contains("change the panel zz on Alpha: refused (No panel zz shows.)"), "{changed}");
    assert_eq!(w.consoles[&ALPHA].panels[0].lines, ["new line"]);
    assert_eq!(w.consoles[&ALPHA].panels[0].progress.as_deref(), Some("40"));
    w.chat(ALPHA, &id('a'), "hide");
    let hidden = &results(&w, hide)[0];
    assert!(hidden.contains("hide the panel p2 on Alpha: done (Panel p2 hidden.)") && hidden.contains("refused (No panel p2 shows.)"), "{hidden}");
    assert_eq!(w.consoles[&ALPHA].panels.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p1", "p3", "p4"]);
}

#[test]
fn a_panel_keeps_to_the_limits_0_10_15_has_and_what_fills_in_to_nothing_never_sinks_it() {
    // Seen on 0.10.15 (29 December 2026, `design/event-rules-bots-panels.md` Q5): an id of 16 characters, a title of 1
    // to 40, lines of 1 to 80; an empty title or line refuses the whole panel; the title is read by its place
    let names = Names::default();
    let (forty, eighty) = ("t".repeat(40), "l".repeat(80));
    assert!(lines::step(&format!("panel news: {forty} || {eighty}"), &names).is_ok(), "40 and 80 are taken");
    assert!(lines::step(&format!("panel news: {forty}x"), &names).unwrap_err().contains("40 characters at most"));
    assert!(lines::step(&format!("panel news: T || {eighty}x"), &names).unwrap_err().contains("80 characters at most"));
    assert!(lines::step("panel abcdefghijklmnopq: T", &names).unwrap_err().contains("16 characters at most"));
    let mut w = checked_world();
    let words = keep_on(&mut w, rule_of("chat words", "", "panel words: button:X=say hi"));
    let empty = keep_on(&mut w, rule_of("join", "", "panel empty: {target}{victim}\npanel some: Title || {target}{victim} || kept || buttons: {victim}, Yes\npanel_update some: {target}{victim}"));
    let long = keep_on(&mut w, rule_of("join", "", "panel long: {player} and {player} || {player} {player} {player} {player}"));
    w.join(ALPHA, 1, "Abcdefghijklmnopqrstu", &id('a'));
    // A title its placeholders fill in to nothing isn't sent; a line or a label that does is left out
    let sent = panels_sent(&w);
    assert!(!sent.iter().any(|a| a[1] == "empty"), "{sent:?}");
    assert!(results(&w, empty)[0].contains("show the panel empty on Alpha: no title to show (its placeholders filled in nothing)"), "{:?}", results(&w, empty));
    assert!(sent.contains(&["show", "some", "Title", "line:kept", "button:Yes"].map(str::to_owned).to_vec()), "{sent:?}");
    assert!(results(&w, empty)[0].contains("change the panel some on Alpha: nothing to change (its placeholders filled in nothing)"), "{:?}", results(&w, empty));
    // Filled longer than the server takes: cut to its limits, never refused whole
    let long_sent = sent.iter().find(|a| a[1] == "long").unwrap();
    assert_eq!((long_sent[2].chars().count(), long_sent[3].chars().count()), (40, "line:".len() + 80), "{long_sent:?}");
    assert!(results(&w, long)[0].contains("show the panel long on Alpha: done"), "{:?}", results(&w, long));
    // A title that reads like a part is only words
    w.chat(ALPHA, &id('a'), "words");
    assert!(results(&w, words)[0].contains("show the panel words on Alpha: done"), "{:?}", results(&w, words));
    let shown = w.consoles[&ALPHA].panels.iter().find(|p| p.id == "words").unwrap();
    assert_eq!((shown.title.as_str(), shown.buttons.len()), ("button:X=say hi", 0));
}

#[test]
fn a_panel_goes_only_to_a_version_it_was_checked_on_and_try_it_says_it_in_full() {
    let mut w = World::new();
    w.server(ALPHA);
    w.version(ALPHA, Some("0.10.16"));
    let rule = keep_on(&mut w, rule_of("join", "", "panel news: Hi {player}\nsay: hello"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    assert!(panels_sent(&w).is_empty(), "never sent blind");
    assert_eq!(w.said(ALPHA), ["hello"], "the rule's other steps go on");
    assert!(results(&w, rule)[0].contains("skipped: panel was checked on Project Reclaimer 0.10.15, and Alpha runs 0.10.16"), "{:?}", results(&w, rule));
    w.version(ALPHA, Some("0.10.15"));
    w.clear();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let tried = w.vergil.rule_edit(&cx, vergil::RuleEdit::Try { rule, server: ALPHA }, &vergil::RuleBy::host(), &[]).tried.unwrap();
    w.settle();
    assert_eq!(tried.said[0], "show the panel news on Alpha (the console's panel show news Hi Example Player)");
    assert!(w.sent.is_empty(), "nothing sent");
}

// ---- panel_press: its fields assumed from the docs ----------------------------------------------------------------

/// The shapes a `panel_press` is read in, as assumed (0.10.15 docs only, 29 December 2026): the session with the host,
/// pressing a real button, confirms which one the server sends (`design/event-rules-bots-panels.md` Q7).
#[test]
fn a_press_on_a_panels_button_fires_for_the_presser_with_its_label_in_each_shape_assumed() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Bo", &id('b'));
    keep_on(&mut w, rule_of("chat vote", "", "panel vote center stays: Next map? || buttons: Guardian, Narrows"));
    let pressed = keep_on(&mut w, rule_of("panel_press vote", "", "say: {player} pressed {button} on {panel}"));
    let narrows = keep_on(&mut w, rule_of("panel_press VOTE narrows", "", "say: {player} wants Narrows"));
    w.chat(ALPHA, &id('a'), "vote");
    w.clear();
    for press in [
        // By its place in the buttons Huragok showed (0 first), the presser by ID
        json!({"id": id('a'), "name": "Ann", "panel": "vote", "button": 0}),
        // By its label, the presser by player_id alone (their name from who's on)
        json!({"player_id": id('b'), "panel_id": "vote", "label": "Narrows"}),
        // The panel as `id` (it isn't a player ID), the presser as by_id, the button as an object
        json!({"id": "vote", "by_id": id('a'), "button": {"label": "Guardian", "index": 0}}),
        // The presser as an object, by name only
        json!({"player": {"name": "Bo"}, "panel": {"id": "vote"}, "button": {"index": 1}}),
        // A place Huragok never showed: said by its number
        json!({"id": id('a'), "panel": "vote", "button": 5}),
    ] {
        w.event(ALPHA, "panel_press", press);
    }
    // Nothing to go on: no panel, or no button
    w.event(ALPHA, "panel_press", json!({"id": id('a'), "button": 0}));
    w.event(ALPHA, "panel_press", json!({"id": id('a'), "panel": "vote"}));
    assert_eq!(
        w.said(ALPHA),
        [
            "Ann pressed Guardian on vote",
            "Bo pressed Narrows on vote",
            "Bo wants Narrows",
            "Ann pressed Guardian on vote",
            "Bo pressed Narrows on vote",
            "Bo wants Narrows",
            "Ann pressed button 6 on vote",
        ]
    );
    assert_eq!(results(&w, pressed).len(), 5);
    assert_eq!(results(&w, narrows).len(), 2);
    let player: String = w.db.conn().query_row("SELECT player FROM event_rule_runs WHERE rule = ?1 ORDER BY id LIMIT 1", [pressed], |r| r.get(0)).unwrap();
    assert_eq!(player, id('a'), "the presser is the trigger's player");
}

#[test]
fn a_press_acts_on_its_presser_through_every_safety_and_only_on_a_version_it_was_checked_on() {
    let mut w = checked_world();
    w.join(ALPHA, 1, "Ann", &id('a'));
    w.join(ALPHA, 2, "Mo", &id('c'));
    w.rank(&id('c'), "Mo", "moderator");
    // A kick on a press needs a condition about the presser, as on any trigger (safety 2)
    assert!(refused(&w, "panel_press quiz Wrong", "", "kick: wrong answer").unwrap().contains("needs a condition about the player"));
    let kick = keep_on(&mut w, rule_of("panel_press quiz Wrong", "not player_rank moderator+", "kick: wrong answer, {player}"));
    w.event(ALPHA, "panel_press", json!({"id": id('a'), "panel": "quiz", "button": "Wrong"}));
    assert_eq!(w.sent_word(ALPHA, "kick").iter().map(|l| l.args[0].clone()).collect::<Vec<_>>(), [id('a')]);
    assert!(results(&w, kick)[0].contains("kick Ann on Alpha"), "{:?}", results(&w, kick));
    // Staff, never (safety 1): the condition says so, and so does the step
    let staff = keep_on(&mut w, rule_of("panel_press quiz Bad", "name_is Mo", "kick: no"));
    w.event(ALPHA, "panel_press", json!({"id": id('c'), "panel": "quiz", "button": "Bad"}));
    assert_eq!(w.sent_word(ALPHA, "kick").len(), 1);
    assert!(results(&w, staff)[0].contains("skipped: Mo is staff, and a rule never acts on staff"), "{:?}", results(&w, staff));
    // Not read on a version it wasn't checked on
    w.version(ALPHA, Some("0.10.16"));
    w.event(ALPHA, "panel_press", json!({"id": id('a'), "panel": "quiz", "button": "Wrong"}));
    assert_eq!(results(&w, kick).len(), 1);
    assert!(w.has_log("panel_press isn't read on Alpha"));
}

// ---- a poll that waits its turn -----------------------------------------------------------------------------------

#[test]
fn a_poll_asked_while_a_vote_or_poll_is_on_screen_is_queued_not_failed() {
    let mut w = checked_world();
    w.consoles.get_mut(&ALPHA).unwrap().poll_on_screen = true;
    let rule = keep_on(&mut w, rule_of("join", "", "poll 30: Next one? || Slayer || Oddball"));
    w.join(ALPHA, 1, "Ann", &id('a'));
    let result = &results(&w, rule)[0];
    assert_eq!(result, "open a poll for 30 s on Alpha: queued (The poll opens after the vote or poll on screen.)");
    // One the server opens at once is done
    w.consoles.get_mut(&ALPHA).unwrap().poll_on_screen = false;
    w.join(ALPHA, 2, "Bo", &id('b'));
    assert!(results(&w, rule)[1].starts_with("open a poll for 30 s on Alpha: done (Poll opened"), "{:?}", results(&w, rule));
}
