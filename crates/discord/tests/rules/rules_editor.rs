//! The event rules' editor in `/huragok setup` (E9 stage 6; P20: editing rules in Discord is a faculty power): the
//! rules listed, a rule from a template (its posts' channel picked from Discord's own list first) or from scratch (a
//! form of lines), turned on and off, moved, its lines changed, where it runs and where it posts picked, tried (shown on
//! the private panel) and sent once, removed after a yes; every change through Vergil, as the window's and the
//! terminal's are, and on the audit feed.

use serde_json::Value;

use discord::fake;

use crate::world::*;

/// The panel as it stands after an interaction: its answer, or what that answer was edited to since.
fn panel(w: &World, interaction: &Value) -> Value {
    match w.fake.original_of(interaction) {
        Some(edited) => edited,
        None => w.fake.answer_to(interaction).map(|a| a["data"].clone()).unwrap_or_default(),
    }
}

fn described(panel: &Value) -> String {
    panel["embeds"][0]["description"].as_str().unwrap_or_default().to_owned()
}

/// Every custom_id on a panel.
fn ids(panel: &Value) -> Vec<String> {
    let rows = panel["components"].as_array().cloned().unwrap_or_default();
    rows.iter().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).filter_map(|c| c["custom_id"].as_str().map(str::to_owned)).collect()
}

/// Every value a panel's picks offer.
fn offered(panel: &Value) -> Vec<String> {
    let rows = panel["components"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .flat_map(|r| r["components"].as_array().cloned().unwrap_or_default())
        .flat_map(|c| c["options"].as_array().cloned().unwrap_or_default())
        .filter_map(|o| o["value"].as_str().map(str::to_owned))
        .collect()
}

/// A press (or pick) by faculty on the setup panel.
fn press(w: &mut World, custom_id: &str, values: &[&str]) -> Value {
    let pressed = w.fake.press_answer(fake::OWNER, custom_id, values);
    let pressed = w.interact(pressed);
    w.advance(2); // Vergil's answer, patched onto the panel through the outbox
    panel(w, &pressed)
}

/// A form sent by faculty.
fn send_form(w: &mut World, custom_id: &str, fields: &[(&str, &str)]) -> Value {
    let sent = w.fake.submit(fake::OWNER, custom_id, fields, None);
    let sent = w.interact(sent);
    w.advance(2);
    panel(w, &sent)
}

fn rules(w: &World) -> Vec<(i64, String, bool, String)> {
    let mut s = w.db.conn().prepare("SELECT id, name, enabled, steps FROM event_rules ORDER BY position").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn faculty_make_a_rule_from_a_template_or_from_scratch_and_change_it_from_setup() {
    let mut w = World::with(&[("feed.audit.enabled", "true")]);
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    let opened = w.interact(opened);
    assert!(ids(&panel(&w, &opened)).contains(&"huragok:s:rules".to_owned()), "an Event rules button on the home page");
    let list = press(&mut w, "huragok:s:rules", &[]);
    assert!(described(&list).contains("**0 rules** of 128 at most, 0 on."), "{}", described(&list));
    let templates = offered(&list);
    assert_eq!(templates.len(), vergil::event_rules::templates::TEMPLATES.len(), "every template offered");
    assert!(templates.contains(&"welcome".to_owned()) && templates.contains(&"full-to-discord".to_owned()));
    // A template with no post: added as it is
    let welcome = press(&mut w, "huragok:s:rules:template:0", &["welcome"]);
    assert!(described(&welcome).contains("WHEN a player joins, on every server"), "{}", described(&welcome));
    let added = press(&mut w, "huragok:s:rt=welcome:add", &[]);
    assert!(described(&added).starts_with("✓ The event rule “A private hello for each player who joins” is made (rule 1), on"), "{}", described(&added));
    assert_eq!(rules(&w).len(), 1);
    // One that posts waits for its channel, picked from Discord's own list (one the bot can't post in is refused)
    let full = press(&mut w, "huragok:s:rules:template:0", &["full-to-discord"]);
    assert!(described(&full).contains("Pick where its posts go") && !ids(&full).iter().any(|id| id.contains(":add")), "{}", described(&full));
    let nowhere = press(&mut w, "huragok:s:rt=full-to-discord:channel", &["4999"]);
    assert!(described(&nowhere).starts_with("The bot can't post in <#4999>"), "{}", described(&nowhere));
    let picked = press(&mut w, "huragok:s:rt=full-to-discord:channel", &[fake::STAFF]);
    let add_off = format!("huragok:s:rt=full-to-discord:addoff:{}", fake::STAFF);
    assert!(ids(&picked).contains(&add_off), "{:?}", ids(&picked));
    let added = press(&mut w, &add_off, &[]);
    assert!(described(&added).contains("is made (rule 2), off"), "{}", described(&added));
    let kept = rules(&w);
    assert!(!kept[1].2 && kept[1].3.contains(fake::STAFF), "off, posting where it was picked: {kept:?}");
    // From scratch: a form of lines; a line that doesn't read is said, nothing kept
    let form = w.fake.press_answer(fake::OWNER, "huragok:s:rules:new", &[]);
    let form = w.interact(form);
    assert_eq!(w.fake.answer_to(&form).unwrap()["type"], 9, "a form");
    let fields = [("name", "Server full"), ("when", "full"), ("only_if", "players 2-128"), ("then", "say: {server} is full\nban: nobody"), ("limits", "")];
    let refused = send_form(&mut w, "huragok:s:rules:form", &fields);
    assert!(described(&refused).starts_with("✗ Not saved: THEN, line 2:") && described(&refused).contains(r"ban\` isn't a THEN Huragok has"), "{}", described(&refused));
    assert_eq!(rules(&w).len(), 2);
    let fields = [("name", "Server full"), ("when", "full"), ("only_if", "players 2-128"), ("then", "say: {server} is full"), ("limits", "")];
    let made = send_form(&mut w, "huragok:s:rules:form", &fields);
    assert!(described(&made).starts_with("✓ The event rule “Server full” is made (rule 3), on"), "{}", described(&made));
    assert!(described(&made).contains("Not again for 30 seconds"), "a state trigger's own limits: {}", described(&made));
    // Changed: its lines in a form, filled with what it has
    let edit = w.fake.press_answer(fake::OWNER, "huragok:s:rule=3:edit", &[]);
    let edit = w.interact(edit);
    let boxes = w.fake.answer_to(&edit).unwrap().to_string();
    assert!(boxes.contains("say: {server} is full") && boxes.contains("players 2-128") && boxes.contains("cooldown 30, per_hour 60, zone local"), "{boxes}");
    let fields = [("name", "Full house"), ("when", "full"), ("only_if", "players 2-128\nstaff_off moderator any"), ("then", "say: {server} is full\npost #staff: {server} filled"), ("limits", "cooldown 600, per_hour 60, zone local")];
    let saved = send_form(&mut w, "huragok:s:rule=3:form", &fields);
    assert!(described(&saved).starts_with("✓ The event rule “Full house” is saved."), "{}", described(&saved));
    assert!(described(&saved).contains("AND no moderator or above is on any server"), "{}", described(&saved));
    // Its posts moved to another channel, picked; where it runs, picked
    let moved = press(&mut w, "huragok:s:rule=3:channel", &[fake::LOGS]);
    assert!(described(&moved).starts_with("✓"), "{}", described(&moved));
    assert!(rules(&w)[2].3.contains(fake::LOGS));
    let alpha = press(&mut w, "huragok:s:rule=3:servers", &[&ALPHA.to_string()]);
    assert!(described(&alpha).contains("WHEN the server fills up, on Alpha"), "{}", described(&alpha));
    // Turned off and on, moved up
    let off = press(&mut w, "huragok:s:rule=1:switch", &[]);
    assert!(described(&off).starts_with("✓ “A private hello for each player who joins” is off"), "{}", described(&off));
    let up = press(&mut w, "huragok:s:rule=3:up", &[]);
    assert!(described(&up).starts_with("✓ “Full house” is now above"), "{}", described(&up));
    // The audit feed says what faculty changed
    w.advance(3);
    let audit = w.posts(fake::LOGS).join("\n");
    assert!(audit.contains("event rules:") && audit.contains("Full house"), "{audit}");
    w.nothing_refused();
}

#[test]
fn a_template_reading_uneven_teams_is_offered_switched_off_only_and_made_off_whatever_was_pressed() {
    // Decided 4 December 2026: a rule using "teams uneven" never acts by itself; the host sets it and turns
    // it on
    let mut w = World::new();
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    let page = press(&mut w, "huragok:s:rules:template:0", &["shuffle-team-games"]);
    assert!(described(&page).contains("Starts switched off") && described(&page).contains("this server's teams are uneven"), "{}", described(&page));
    let ids = ids(&page);
    assert!(ids.contains(&"huragok:s:rt=shuffle-team-games:addoff".to_owned()), "{ids:?}");
    assert!(!ids.contains(&"huragok:s:rt=shuffle-team-games:add".to_owned()), "no Add it: {ids:?}");
    // A press of Add it from an older panel: still made off
    let added = press(&mut w, "huragok:s:rt=shuffle-team-games:add", &[]);
    assert!(described(&added).contains("is made (rule 1), off: a rule that reads uneven teams always starts off"), "{}", described(&added));
    assert!(!rules(&w)[0].2, "kept off");
}

#[test]
fn each_template_is_offered_and_added_on_or_off_as_picked_and_the_pickers_say_which() {
    // Picked 22 December 2026: 19 start on, 9 off
    let mut w = World::new();
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    let list = press(&mut w, "huragok:s:rules", &[]);
    let label = |key: &str| -> String {
        let rows = list["components"].as_array().cloned().unwrap_or_default();
        let options: Vec<Value> = rows.iter().flat_map(|r| r["components"].as_array().cloned().unwrap_or_default()).flat_map(|c| c["options"].as_array().cloned().unwrap_or_default()).collect();
        options.iter().find(|o| o["value"] == key).and_then(|o| o["label"].as_str()).unwrap_or_default().to_owned()
    };
    assert_eq!(label("game-night"), "Friday game night (starts off)");
    assert_eq!(label("welcome"), "A private hello for each player who joins");
    let night = press(&mut w, "huragok:s:rules:template:0", &["game-night"]);
    assert!(described(&night).contains("Starts switched off when added"), "{}", described(&night));
    let offered = ids(&night);
    assert!(offered.contains(&"huragok:s:rt=game-night:addoff".to_owned()) && !offered.contains(&"huragok:s:rt=game-night:add".to_owned()), "{offered:?}");
    let added = press(&mut w, "huragok:s:rt=game-night:addoff", &[]);
    assert!(described(&added).contains("is made (rule 1), off"), "{}", described(&added));
    let welcome = press(&mut w, "huragok:s:rules:template:0", &["welcome"]);
    assert!(described(&welcome).contains("Starts on when added."), "{}", described(&welcome));
    let added = press(&mut w, "huragok:s:rt=welcome:add", &[]);
    assert!(described(&added).contains("is made (rule 2), on"), "{}", described(&added));
    assert_eq!(rules(&w).iter().map(|r| r.2).collect::<Vec<_>>(), [false, true]);
}

/// The service answers an editor's request in the same turn as the press: the panel's change (an edit of the
/// press's own answer) waits for that answer to be taken, as Discord refuses an edit of an answer that isn't there
/// yet, so "Saving it…" never stays (audit 2026-12-07, C5).
#[test]
fn the_editors_answer_waits_for_the_presss_own_answer() {
    let mut w = World::new();
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    press(&mut w, "huragok:s:rules:template:0", &["welcome"]);
    let add = w.fake.press_answer(fake::OWNER, "huragok:s:rt=welcome:add", &[]);
    let clock = w.clock();
    w.bot.input(&discord::Cx { db: w.db.conn(), clock }, discord::Input::Dispatch { event: "INTERACTION_CREATE".into(), data: add.clone() });
    let first = w.bot.take_effects();
    let answer = first.iter().find_map(|e| match e {
        discord::Effect::Http { id, call } if call.path.ends_with("/callback") => Some((*id, call.clone())),
        _ => None,
    });
    let asked = first.into_iter().find_map(|e| match e {
        discord::Effect::Rules { ask, by, edit } => Some((ask, by, edit)),
        _ => None,
    });
    let (answer_id, answer_call) = answer.expect("the press answered");
    let (ask, by, edit) = asked.expect("Vergil asked");
    // As the service does it: Vergil's answer at once
    let channels = w.bot.postable_channels();
    let answered = {
        let cx = vergil::Cx { book: vergil::Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
        w.vergil.rule_edit(&cx, edit, &by, &channels)
    };
    w.bot.rules_answered(&discord::Cx { db: w.db.conn(), clock }, ask, answered);
    let edits = w.bot.take_effects().iter().filter(|e| matches!(e, discord::Effect::Http { call, .. } if call.path.ends_with("messages/@original"))).count();
    assert_eq!(edits, 0, "the panel's change never goes while the press's own answer is on its way");
    let outcome = fake::serve::answer(&mut w.fake, &answer_call, Some(fake::TOKEN));
    w.bot.input(&discord::Cx { db: w.db.conn(), clock }, discord::Input::Http { id: answer_id, outcome });
    w.settle();
    w.advance(3);
    assert!(described(&panel(&w, &add)).contains("is made (rule 1)"), "{}", described(&panel(&w, &add)));
    w.nothing_refused();
}

#[test]
fn a_rule_is_tried_privately_sent_once_and_removed_only_after_a_yes_and_only_by_faculty() {
    let mut w = World::new();
    let rule = vergil::event_rules::EventRule::new("Full", vergil::event_rules::Trigger::Full, vec![vergil::event_rules::Step::Say {
        to: vergil::event_rules::Where::Here,
        text: "{server} is full".into(),
        color: None,
    }]);
    vergil::Book::new(w.db.conn()).save_event_rule(&rule, "Host", 0).unwrap().unwrap();
    let page = press(&mut w, "huragok:s:rules:pick:0", &["1"]);
    assert!(ids(&page).contains(&"huragok:s:rule=1:try".to_owned()), "{:?}", ids(&page));
    let tried = press(&mut w, "huragok:s:rule=1:try", &[&ALPHA.to_string()]);
    let text = described(&tried);
    assert!(text.contains("**A dry run on Alpha**: nothing was sent") && text.contains("• say on Alpha: “Alpha is full”"), "{text}");
    assert!(!w.sent.iter().any(|(_, line)| line.starts_with("say")), "nothing sent");
    let send = ids(&tried).into_iter().find(|id| id.starts_with("huragok:s:rule=1:send:")).expect("Send it once");
    let sent = press(&mut w, &send, &[]);
    assert!(described(&sent).starts_with("✓ “Full” was sent once on Alpha, as a test run"), "{}", described(&sent));
    assert!(w.sent.iter().any(|(server, line)| *server == ALPHA && line == "say Alpha is full"), "{:?}", w.sent);
    let again = press(&mut w, &send, &[]);
    assert!(described(&again).starts_with("✗ That dry run has gone"), "{}", described(&again));
    // Removing asks first
    let asked = press(&mut w, "huragok:s:rule=1:remove", &[]);
    assert!(described(&asked).starts_with("Remove “Full”?"), "{}", described(&asked));
    assert_eq!(rules(&w).len(), 1);
    let removed = press(&mut w, "huragok:s:rule=1:removesure", &[]);
    assert!(described(&removed).starts_with("✓ “Full” is removed."), "{}", described(&removed));
    assert!(rules(&w).is_empty());
    // Below faculty, the pages aren't theirs, nor are the forms
    let by_admin = w.fake.press_answer(fake::ADMIN, "huragok:s:rules", &[]);
    let by_admin = w.interact(by_admin);
    assert!(w.fake.answer_text(&by_admin).contains("for faculty"), "{}", w.fake.answer_text(&by_admin));
    let form = w.fake.submit(fake::ADMIN, "huragok:s:rules:form", &[("name", "x"), ("when", "join"), ("then", "say: x")], None);
    let form = w.interact(form);
    assert!(w.fake.answer_text(&form).contains("for faculty"));
    assert!(rules(&w).is_empty());
    w.nothing_refused();
}

#[test]
fn a_rule_from_scratch_takes_any_of_and_otherwise_lines_and_its_marks_are_listed_and_lifted_after_a_yes() {
    let mut w = World::with(&[]);
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    press(&mut w, "huragok:s:rules", &[]);
    let fields = [
        ("name", "Kick vote wars"),
        ("when", "vote kick"),
        ("only_if", "any_of\nor marked kick_voted_by player+target\nor marked kick_voted player+target"),
        ("then", "cancel_vote\ntell_player: Not yet: {left} left.\notherwise: mark kick_voted player+target 1h\notherwise: mark kick_voted_by target+player 30m"),
        ("limits", "cooldown 0"),
    ];
    let made = send_form(&mut w, "huragok:s:rules:form", &fields);
    assert!(described(&made).starts_with("✓ The event rule “Kick vote wars” is made"), "{}", described(&made));
    let (otherwise, conditions): (String, String) = w.db.conn().query_row("SELECT otherwise, conditions FROM event_rules", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(otherwise.contains("kick_voted_by") && conditions.contains("any_of"), "{otherwise} {conditions}");
    // Its lines, read back in the form as they were written
    let id: i64 = w.db.conn().query_row("SELECT id FROM event_rules", [], |r| r.get(0)).unwrap();
    let page = press(&mut w, "huragok:s:rules:pick:0", &[&id.to_string()]);
    assert!(described(&page).contains(r"OTHERWISE mark the player kick\_voted about the vote's target for 1 hour"), "{}", described(&page));
    // A mark, listed with whom it's on and how long it has left; lifted only after a yes
    let now = jiff::Timestamp::now().as_second();
    let book = vergil::Book::new(w.db.conn());
    book.record_join(&"a".repeat(64), "Ann", None, now).unwrap();
    book.record_join(&"b".repeat(64), "Bo", None, now).unwrap();
    w.db.conn().execute("INSERT INTO rule_marks (name, player, about, server, until, made) VALUES ('kick_voted', ?1, ?2, 0, ?3, ?4)", db::rusqlite::params!["a".repeat(64), "b".repeat(64), now + 1800, now]).unwrap();
    let marks = press(&mut w, "huragok:s:marks", &[]);
    assert!(described(&marks).contains("`kick_voted` on **Ann** about **Bo**, every server, 30 minutes left"), "{}", described(&marks));
    let asked = press(&mut w, "huragok:s:marks:pick", &["0"]);
    assert!(described(&asked).contains("Lift `kick_voted` on **Ann** about **Bo**?") && ids(&asked).contains(&"huragok:s:marks:lift:0".to_owned()), "{}", described(&asked));
    assert_eq!(w.db.conn().query_row("SELECT count(*) FROM rule_marks", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "not before the yes");
    let lifted = press(&mut w, "huragok:s:marks:lift:0", &[]);
    assert!(described(&lifted).starts_with(r"✓ The mark kick\_voted is lifted."), "{}", described(&lifted));
    assert_eq!(w.db.conn().query_row("SELECT count(*) FROM rule_marks", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

/// A rule on the vote gate, made from its lines: made off (a tier C step), its restart switch read from the limits, and
/// its page says where the gate isn't known to be on, as the host adds it by hand (decided 29 December 2026).
#[test]
fn a_rule_on_the_vote_gate_is_made_off_and_its_page_says_the_gate_is_added_by_hand() {
    let mut w = World::with(&[]);
    let opened = w.fake.slash(fake::OWNER, "huragok", Some("setup"), &[]);
    w.interact(opened);
    press(&mut w, "huragok:s:rules", &[]);
    let fields = [
        ("name", "No revenge votes"),
        ("when", "vote_gate kick"),
        ("only_if", "marked kick_voted_by player+target"),
        ("then", "deny_vote: Not yet: {left} left.\notherwise: allow_vote\notherwise: mark kick_voted_by target+player 30m"),
        ("limits", "cooldown 0"),
    ];
    let made = send_form(&mut w, "huragok:s:rules:form", &fields);
    assert!(described(&made).contains("off: a rule that changes what plays, the server's live settings, its votes, or restarts it always starts off"), "{}", described(&made));
    let id: i64 = w.db.conn().query_row("SELECT id FROM event_rules", [], |r| r.get(0)).unwrap();
    w.roster(); // the fleet's roster, each tick: where the gate isn't known to be on
    let page = press(&mut w, "huragok:s:rules:pick:0", &[&id.to_string()]);
    assert!(described(&page).contains("Huragok couldn't read whether the dedicated.toml of Alpha and Bravo has the vote gate on"), "{}", described(&page));
    // A live setting's rule: its restart switch from the limits line
    let fields = [("name", "Night name"), ("when", "every 30"), ("only_if", ""), ("then", "server_name: {server} by night"), ("limits", "restart keep")];
    send_form(&mut w, "huragok:s:rules:form", &fields);
    let kept: i64 = w.db.conn().query_row("SELECT reset_at_restart FROM event_rules WHERE name = 'Night name'", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 0, "kept through restarts, as the limits line says");
}
