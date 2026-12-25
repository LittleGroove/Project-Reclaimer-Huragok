//! The first start's offer to take over from the Python Huragok (D25), and the window that shows the takeover as it
//! goes: drawn headless (`egui_kittest`) and clicked as a host does. Nothing is taken over without the host's yes.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gui::first::{Answer, Found, Progress, Step, TakeoverOffer};

fn found() -> Found {
    Found {
        found: "Python Huragok 0.7.1 in C:\\Huragok: 3 servers (2 running), running (process 4242)".into(),
        steps: vec!["close it (process 4242): every server keeps running".into(), "make its last export".into()],
        notes: vec!["this Huragok's own database is set aside beside it as it is, never deleted".into()],
        ..Found::default()
    }
}

fn offer(found: Found) -> Harness<'static, TakeoverOffer> {
    let mut harness = Harness::builder().with_size([900.0, 560.0]).build_ui_state(|ui, page: &mut TakeoverOffer| page.ui(ui), TakeoverOffer::new(found));
    harness.run();
    harness
}

fn click<S>(harness: &mut Harness<'static, S>, label: &str) {
    harness.get_by_label(label).hover();
    harness.run();
    harness.get_by_label(label).click();
    harness.run();
}

#[test]
fn the_offer_says_what_was_found_and_what_would_happen_and_waits_for_a_yes() {
    let mut harness = offer(found());
    harness.get_by_label_contains("3 servers (2 running), running (process 4242)");
    harness.get_by_label_contains("1. close it (process 4242): every server keeps running");
    harness.get_by_label_contains("set aside beside it");
    assert_eq!(harness.state().chosen, None, "nothing until the host answers");
    click(&mut harness, "Take over");
    assert_eq!(harness.state().chosen, Some(Answer::TakeOver));

    let mut harness = offer(found());
    click(&mut harness, "Not now");
    assert_eq!(harness.state().chosen, Some(Answer::NotNow));
}

#[test]
fn an_offer_that_cant_go_ahead_says_why_and_has_no_take_over_button() {
    let refused = Found { refused: Some("its exporter writes another draft of the database: update it first".into()), ..found() };
    let harness = offer(refused);
    harness.get_by_label_contains("It can't be taken over now: its exporter writes another draft");
    assert!(harness.query_by_label("Take over").is_none(), "no way to take over");
    assert!(harness.query_by_label("Not now").is_some());
}

#[test]
fn a_takeover_stopped_half_way_is_finished_or_undone() {
    let mut harness = offer(Found { resume: true, ..found() });
    harness.get_by_label_contains("stopped before it was done");
    click(&mut harness, "Undo it: give the servers back to the Python Huragok");
    assert_eq!(harness.state().chosen, Some(Answer::Undo));
    let mut harness = offer(Found { resume: true, ..found() });
    click(&mut harness, "Finish taking over");
    assert_eq!(harness.state().chosen, Some(Answer::TakeOver));
}

#[test]
fn the_takeover_is_shown_as_it_goes_and_closes_only_once_its_done() {
    let page = Progress::new("Huragok: taking over", vec!["To go back: `huragok takeover --undo`".into()]);
    let mut harness = Harness::builder().with_size([900.0, 520.0]).build_ui_state(|ui, page: &mut Progress| page.ui(ui), page);
    harness.state_mut().take(Step::Said("Closing the Python Huragok (process 4242): every server keeps running".into()));
    harness.run();
    harness.get_by_label_contains("Closing the Python Huragok");
    harness.get_by_label_contains("Don't close this until it's done");
    assert!(harness.query_by_label("Close").is_none(), "no Close while it works");
    harness.state_mut().take(Step::Said("Picked up Alpha (process 77), still running\u{1b}[31m".into()));
    harness.state_mut().take(Step::Done(Ok("Taken over".into())));
    harness.run();
    harness.get_by_label_contains("Picked up Alpha (process 77), still running");
    harness.get_by_label_contains("huragok takeover --undo");
    click(&mut harness, "Close");
    assert!(harness.state().closed);
}

#[test]
fn a_database_of_its_own_is_merged_or_set_aside_as_the_host_picks_never_by_itself() {
    // D49: the offer's take-over buttons are the host's two answers
    let asks = Found { asks: Some("This Huragok has a database of its own (3 players): merge the Python Huragok's export into it, or set it aside".into()), ..found() };
    let mut harness = offer(asks.clone());
    harness.get_by_label_contains("This Huragok has a database of its own (3 players)");
    assert!(harness.query_by_label("Take over").is_none(), "no take over without the choice");
    click(&mut harness, "Take over, merging the export into this Huragok's database");
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: false }));
    assert!(harness.query_by_label("Bring them in too…").is_none(), "no Discord question when this Huragok has no tickets");
    let mut harness = offer(asks.clone());
    click(&mut harness, "Take over, setting this Huragok's database aside");
    assert_eq!(harness.state().chosen, Some(Answer::SetAside));
    let mut harness = offer(Found { resume: true, ..asks });
    click(&mut harness, "Finish, merging the export into this Huragok's database");
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: false }));
}

#[test]
fn the_python_bots_discord_records_come_into_a_merge_only_after_two_yeses() {
    // Decided 2026-12-03 (D26's pattern): this Huragok has Discord tickets of its own
    let asks = Found {
        asks: Some("This Huragok has a database of its own (3 players, 2 Discord tickets): merge it, or set it aside".into()),
        discord_asks: Some("Merging, the Python bot's Discord records stay out, as this Huragok has 2 Discord tickets of its own. Bring them in too?".into()),
        ..found()
    };
    let merge = "Take over, merging the export into this Huragok's database";
    // Not asked: they stay out
    let mut harness = offer(asks.clone());
    harness.get_by_label_contains("the Python bot's Discord records stay out");
    click(&mut harness, merge);
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: false }));
    // One yes isn't enough
    let mut harness = offer(asks.clone());
    click(&mut harness, "Bring them in too…");
    harness.get_by_label_contains("Bring them in too?");
    click(&mut harness, "Yes");
    harness.get_by_label_contains("Sure? Two bots' tickets under one bot");
    click(&mut harness, merge);
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: false }));
    // A no goes back to the start
    let mut harness = offer(asks.clone());
    click(&mut harness, "Bring them in too…");
    click(&mut harness, "Yes");
    click(&mut harness, "No");
    harness.get_by_label("Bring them in too…");
    // Two yeses: they come
    let mut harness = offer(asks.clone());
    click(&mut harness, "Bring them in too…");
    click(&mut harness, "Yes");
    click(&mut harness, "Yes, bring them in");
    harness.get_by_label_contains("the Python bot's Discord records come too");
    click(&mut harness, merge);
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: true }));
    // Said yes to twice, then taken back
    let mut harness = offer(asks.clone());
    click(&mut harness, "Bring them in too…");
    click(&mut harness, "Yes");
    click(&mut harness, "Yes, bring them in");
    click(&mut harness, "Leave them out");
    click(&mut harness, merge);
    assert_eq!(harness.state().chosen, Some(Answer::Merge { discord: false }));
    // Set aside: nothing of Discord's to ask
    let mut harness = offer(asks);
    click(&mut harness, "Take over, setting this Huragok's database aside");
    assert_eq!(harness.state().chosen, Some(Answer::SetAside));
}
