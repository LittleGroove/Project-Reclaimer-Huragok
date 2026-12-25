//! Huragok's own updates on Discord (D25): a new version out said once, a failed install one card however many tries
//! (closed when an update works), a version put back because it didn't start, each saying why. The Python version's
//! `supervisor.update_failed` alert (feeds.py) and its card that closes when one works.

use discord::{Happened, fake};
use serde_json::json;

use crate::world::*;

fn huragok(w: &mut World, name: &str, data: serde_json::Value) {
    w.happened(Happened::Huragok { name: name.into(), data });
    w.advance(2);
}

fn said(w: &World, words: &str) -> usize {
    [fake::LOGS, fake::ALERTS, fake::STAFF].iter().flat_map(|channel| w.posts(channel)).filter(|post| post.contains(words)).count()
}

#[test]
fn a_new_version_says_what_it_is_where_to_read_about_it_and_how_its_installed() {
    let mut w = World::with(&[("feed.alerts.enabled", "true")]);
    w.advance(3);
    assert!(w.online());
    huragok(&mut w, "update.available", json!({"version": "0.8.1", "beta": false, "page": "https://github.com/x/y/releases/tag/v0.8.1", "auto": false}));
    assert_eq!(said(&w, "Huragok 0.8.1 is out: https://github.com/x/y/releases/tag/v0.8.1."), 1, "{:?}", w.posts(fake::LOGS));
    assert_eq!(said(&w, "`huragok update`"), 1);
    huragok(&mut w, "update.available", json!({"version": "0.8.2-beta.1", "beta": true, "page": "p", "auto": true}));
    assert_eq!(said(&w, "Huragok 0.8.2-beta.1 (a beta) is out"), 1);
    assert_eq!(said(&w, "It installs by itself at the next quiet moment"), 1);
}

#[test]
fn a_failed_update_and_one_put_back_say_why_and_an_update_that_works_closes_the_failure() {
    let mut w = World::with(&[("feed.alerts.enabled", "true")]);
    w.advance(3);
    huragok(&mut w, "update.failed", json!({"version": "0.8.1", "why": "huragok.exe doesn't match GitHub's checksum; nothing was changed"}));
    assert_eq!(said(&w, "Huragok couldn't update to 0.8.1: huragok.exe doesn't match GitHub's checksum"), 1);
    let open = || "SELECT COUNT(*) FROM tickets WHERE problem = 'update' AND state IN ('open', 'active')";
    assert_eq!(w.count(open()), 1);
    huragok(&mut w, "update.failed", json!({"version": "0.8.1", "why": "again"}));
    assert_eq!(w.count(open()), 1, "one card however many tries");
    huragok(&mut w, "update.put_back", json!({"version": "0.8.1", "back": "0.8.0", "why": "it ended at once, without coming up"}));
    assert_eq!(said(&w, "Huragok 0.8.1 didn't start (it ended at once, without coming up), so 0.8.0 was put back and started again."), 1);
    w.happened(Happened::Started { version: "0.8.2".into() });
    w.advance(2);
    assert_eq!(w.count(open()), 0, "an update that worked closes it");
}
