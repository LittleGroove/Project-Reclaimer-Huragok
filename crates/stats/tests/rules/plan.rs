//! Whether a server reports through the relay, where to, and giving up (`tests/servers/test_tempdiscord.py`'s
//! statsrelay tests and `test_audit_0_6_1_stats.py` 1.1), as B1 makes them: nothing written into a server's files.

use stats::plan::{Plan, REFUSALS, Refusals, RelayRow, StatsServer, learned, plan, ports, row, save, stats_server};

use crate::kit::*;

const PUBLIC_09: &str = "http://148.251.153.44:8790";
const PUBLIC_010: &str = "http://148.251.153.44:8792";

#[test]
fn two_refusals_in_a_row_stop_it_for_that_server_and_it_stays_aside() {
    let mut refusals = Refusals::default();
    assert_eq!(refusals.answered("POST", "/v1/matches", 401), None, "once: could be the report");
    let why = refusals.answered("POST", "/v1/matches", 401).expect("twice in a row: Huragok steps aside");
    assert!(why.contains(&format!("{REFUSALS} game reports in a row")) && why.contains("POST /v1/matches"));
    let mut kept = RelayRow { upstream: Some("http://203.0.113.1:8792".into()), gave_up: Some(ENDED), why: Some(why), ..RelayRow::default() };
    let (done, said) = plan(true, &StatsServer::Named("http://203.0.113.1:8792".into()), &mut kept);
    assert!(matches!(done, Plan::Own { ref why } if why.contains("stood aside for good")), "{done:?}");
    assert!(said.is_none() && kept.gave_up.is_some());
}

#[test]
fn a_lookups_404_is_the_services_answer_never_a_refusal() {
    // 0.10.9 asks GET /v1/unlocks/revision as it starts, which the service answers 404: 0.6.x took two of those for
    // refused reports and stopped standing in the middle for good, on every server (the live servers, 22 November 2026)
    let mut refusals = Refusals::default();
    for _ in 0..5 {
        assert_eq!(refusals.answered("GET", "/v1/unlocks/revision", 404), None);
        assert_eq!(refusals.answered("POST", "/v1/unlocks/lookup?protocol=4", 404), None);
    }
    assert_eq!(refusals.answered("POST", "/v1/matches", 404), None);
    assert!(refusals.answered("POST", "/v1/matches", 404).is_some(), "two games turned down");
}

#[test]
fn busy_or_unreachable_isnt_a_refusal_and_a_report_taken_starts_the_count_again() {
    let mut refusals = Refusals::default();
    for status in [502, 503, 408, 429, 500] {
        assert_eq!(refusals.answered("POST", "/v1/matches", status), None, "{status}");
        assert_eq!(refusals.answered("POST", "/v1/matches", status), None, "{status}");
    }
    assert_eq!(refusals.answered("POST", "/v1/matches", 422), None);
    assert_eq!(refusals.answered("POST", "/v1/matches", 202), None);
    assert_eq!(refusals.answered("POST", "/v1/matches", 422), None, "not two in a row");
}

#[test]
fn a_give_up_holds_only_while_the_server_reports_to_that_service() {
    // A live install's new test server (25 November 2026) took the name of one the public 0.9 service turned down on
    // 8 November, and Huragok left its games out without a word. Reporting elsewhere now: back on. Still where it was
    // turned down (0.9's address or 0.10's for it): aside
    let gave_up = || RelayRow { upstream: Some(PUBLIC_09.into()), gave_up: Some(ENDED), why: Some("refused (422)".into()), ..RelayRow::default() };
    let mut new = gave_up();
    let (done, said) = plan(true, &StatsServer::Named("http://203.0.113.9:8792".into()), &mut new);
    assert_eq!(done, Plan::Relay { upstream: "http://203.0.113.9:8792".into() });
    assert!(said.unwrap().starts_with("the stats relay is back on"));
    assert_eq!((new.gave_up, new.why), (None, None));
    let mut old = gave_up();
    let (done, _) = plan(true, &StatsServer::Named(PUBLIC_010.into()), &mut old);
    assert!(matches!(done, Plan::Own { .. }), "the same service, moved in 0.10");
    assert!(old.gave_up.is_some());
    // Learned from its log while aside (it reports on its own then)
    let mut heard = gave_up();
    assert!(learned(&mut heard, PUBLIC_010).is_none() && heard.gave_up.is_some());
    assert!(learned(&mut heard, "http://203.0.113.9:8792").unwrap().contains("back on from its next start"));
    assert_eq!(heard.upstream.as_deref(), Some("http://203.0.113.9:8792"));
}

#[test]
fn the_service_is_learned_from_the_log_and_off_is_left_alone() {
    let mut kept = RelayRow::default();
    let (done, _) = plan(true, &StatsServer::Default, &mut kept);
    assert!(matches!(done, Plan::Own { ref why } if why.contains("isn't known yet")), "waiting until it has said where");
    assert!(learned(&mut kept, "http://stats.ibigs.us:8792").unwrap().contains("from its next start"));
    assert_eq!(plan(true, &StatsServer::Default, &mut kept).0, Plan::Relay { upstream: "http://stats.ibigs.us:8792".into() });
    assert!(learned(&mut kept, "http://127.0.0.1:45812").is_none(), "a relay's address says nothing");
    assert_eq!(kept.upstream.as_deref(), Some("http://stats.ibigs.us:8792"));
    let (done, _) = plan(true, &StatsServer::Off, &mut kept);
    assert!(matches!(done, Plan::Own { ref why } if why.contains("reports nowhere")));
    let (done, _) = plan(false, &StatsServer::Named("http://x:1".into()), &mut kept);
    assert!(matches!(done, Plan::Own { ref why } if why.contains("relay is off")));
}

#[test]
fn a_relay_address_nobody_knows_is_never_taken_for_the_service() {
    // A server pointed at a relay port this Huragok has no record of (the Python version's, from one that didn't stop
    // cleanly, or a folder from another install): taken for the real service, every report went to a port nobody
    // listened on
    let file = "stats_server = \"http://127.0.0.1:45999\"\n[[server]]\nname = \"One\"\n";
    assert_eq!(stats_server(file, None), StatsServer::Default);
    let mut kept = RelayRow::default();
    assert!(matches!(plan(true, &stats_server(file, None), &mut kept).0, Plan::Own { .. }), "nothing known: on its own");
    assert!(learned(&mut kept, "http://127.0.0.1:45999").is_none());
}

#[test]
fn a_service_the_relay_cant_speak_to_reports_on_its_own() {
    let mut kept = RelayRow::default();
    let (done, _) = plan(true, &StatsServer::Named("https://stats.example".into()), &mut kept);
    assert!(matches!(done, Plan::Own { ref why } if why.contains("https")));
}

#[test]
fn a_servers_relay_row_is_kept_whole_and_its_port_listened_on_again() {
    let db = database();
    let c = db.conn();
    assert_eq!(row(c, SPR1).unwrap(), RelayRow::default());
    let kept = RelayRow { upstream: Some(PUBLIC_010.into()), port: Some(45_777), gave_up: None, why: None };
    save(c, SPR1, &kept).unwrap();
    save(c, SPR2, &RelayRow { upstream: Some(PUBLIC_010.into()), ..RelayRow::default() }).unwrap();
    assert_eq!(row(c, SPR1).unwrap(), kept);
    assert_eq!(ports(c).unwrap().iter().map(|(s, p, _)| (*s, *p)).collect::<Vec<_>>(), [(SPR1, 45_777)]);
}
