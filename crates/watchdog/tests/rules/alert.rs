//! F1: restarts carry on with no cap, and six in an hour raise an alert (no Python test: the Python version only
//! logged more than six).

use superintendent::jiff::{SignedDuration, Timestamp};
use watchdog::*;

use crate::harness::*;

fn minutes_ago(minutes: &[i64]) -> Vec<Timestamp> {
    minutes.iter().map(|m| now().wall - SignedDuration::from_mins(*m)).collect()
}

#[test]
fn six_automatic_restarts_in_an_hour_raise_the_alert_once() {
    let mut alert = RestartAlert::new(None);
    assert!(alert.look(&minutes_ago(&[50, 40, 30, 20, 10]), &now()).is_empty(), "five: not yet");
    let effects = alert.look(&minutes_ago(&[50, 40, 30, 20, 10, 0]), &now());
    assert_eq!(events(&effects), [Event::RestartLoop { count: 6 }]);
    assert_eq!(
        logs(&effects),
        [
            "restarted 6 times in the last hour, by Huragok or after a crash: its history says why each time. It keeps \
          being started again"
        ]
    );
    assert_eq!(alert.raised_at(), Some(now().wall), "kept, so Huragok's own restart doesn't raise it again");
    assert!(
        alert.look(&minutes_ago(&[50, 40, 30, 20, 10, 0, 0]), &at(NOW + 60.0)).is_empty(),
        "once, not each restart"
    );
    assert_eq!(ALERT_AT, 6);
}

#[test]
fn restarts_older_than_an_hour_dont_count() {
    let mut alert = RestartAlert::new(None);
    assert!(alert.look(&minutes_ago(&[300, 120, 61, 60, 30, 0]), &now()).is_empty(), "three in the last hour");
}

#[test]
fn a_loop_that_carries_on_is_raised_again_each_hour_and_its_end_is_said_once() {
    let mut alert = RestartAlert::new(None);
    let mut raised = 0;
    let mut over = Vec::new();
    // A restart every 5 minutes for three hours, then none
    for minute in 0..=240i64 {
        let when = at(NOW + 60.0 * minute as f64);
        let restarts: Vec<Timestamp> =
            (0..=minute.min(180)).filter(|m| m % 5 == 0).map(|m| now().wall + SignedDuration::from_mins(m)).collect();
        for event in events(&alert.look(&restarts, &when)) {
            match event {
                Event::RestartLoop { .. } => raised += 1,
                Event::RestartLoopOver { count } => over.push((minute, count)),
                other => panic!("{other:?}"),
            }
        }
    }
    assert_eq!(raised, 4, "at 25 minutes, then each hour while it lasts (85, 145, 205)");
    assert_eq!(over, [(215, 5)], "said once, when under six in the last hour");
    assert_eq!(alert.raised_at(), None);
}

#[test]
fn an_alert_kept_through_huragoks_restart_isnt_raised_again_within_the_hour() {
    let restarts = minutes_ago(&[50, 40, 30, 20, 10, 0]);
    let mut alert = RestartAlert::new(Some(now().wall - SignedDuration::from_mins(20)));
    assert!(alert.look(&restarts, &now()).is_empty());
    let mut alert = RestartAlert::new(Some(now().wall - SignedDuration::from_mins(61)));
    assert_eq!(events(&alert.look(&restarts, &now())), [Event::RestartLoop { count: 6 }]);
}

#[test]
fn a_clock_set_back_never_holds_the_alert_up() {
    // Raised "in the future" by a clock that was set back: counted as long ago.
    let restarts = minutes_ago(&[50, 40, 30, 20, 10, 0]);
    let mut alert = RestartAlert::new(Some(now().wall + SignedDuration::from_hours(5)));
    assert_eq!(events(&alert.look(&restarts, &now())), [Event::RestartLoop { count: 6 }]);
}

#[test]
fn the_alerts_events_have_names_the_bot_and_the_gui_know() {
    assert_eq!(Event::RestartLoop { count: 6 }.name(), "server.restart_loop");
    assert_eq!(Event::RestartLoopOver { count: 2 }.name(), "server.restart_loop_over");
    assert_eq!(Event::Hung { status_age: None }.name(), "server.hung");
    assert_eq!(Event::Recovered.name(), "server.recovered");
}
