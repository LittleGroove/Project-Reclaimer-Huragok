use super::*;

const V9: Version = Version::new(0, 10, 9);
const V12: Version = Version::new(0, 10, 12);
const V13: Version = Version::new(0, 10, 13);

static STATUS: Reader = Reader { id: "status.json", name: "status.json reader", reads: "status.json", verified: &[V9, V12] };
static LOG: Reader = Reader { id: "server.log", name: "server.log reader", reads: "server.log", verified: &[V12] };

#[test]
fn a_reader_covers_the_versions_it_was_verified_against_and_older_ones_never_a_newer_one() {
    assert_eq!(STATUS.newest(), V12);
    assert!(STATUS.covers(V12) && STATUS.covers(V9) && STATUS.covers(Version::new(0, 9, 23)));
    assert!(!STATUS.covers(V13));
    assert!(!STATUS.covers(Version::new(1, 0, 0)));
}

#[test]
fn a_newer_version_marks_every_reader_behind_it_unverified_and_says_so_once_for_all() {
    let mut guard = Guard::new(&[&STATUS, &LOG]);
    assert!(guard.verdict("status.json").is_verified(), "a version not said yet judges nothing");
    assert!(!guard.set_version(Some(V12)), "the first version said isn't a change");
    assert!(guard.verdict("server.log").is_verified());
    assert!(guard.behind().is_empty());
    assert!(guard.set_version(Some(V13)), "another program");
    assert_eq!(guard.verdict("status.json"), Verdict::Unverified { newer: Some(V13), unexpected: vec![] });
    assert_eq!(guard.behind().iter().map(|r| r.id).collect::<Vec<_>>(), ["status.json", "server.log"]);
    assert_eq!(guard.unverified().len(), 2);
    assert!(!guard.set_version(None), "a version not said changes nothing");
    assert_eq!(guard.version(), Some(V13));
}

#[test]
fn something_unexpected_marks_its_reader_alone_unverified_said_once_and_kept_few() {
    let mut guard = Guard::new(&[&STATUS, &LOG]);
    guard.set_version(Some(V12));
    let field = Unexpected::field("status.json", "queue_depth");
    assert!(guard.saw("status.json", field.clone()));
    assert!(!guard.saw("status.json", field.clone()), "said once");
    assert!(!guard.saw("rcon", field.clone()), "a reader it doesn't guard takes nothing");
    assert_eq!(guard.verdict("status.json"), Verdict::Unverified { newer: None, unexpected: vec![field.clone()] });
    assert!(guard.verdict("server.log").is_verified());
    for n in 0..20 {
        guard.saw("status.json", Unexpected::field("status.json", &format!("f{n}")));
    }
    assert_eq!(guard.unexpected("status.json").len(), KEPT, "nothing grows forever");
    // A new program: what the old one said is forgotten
    assert!(guard.set_version(Some(V13)));
    assert!(guard.unexpected("status.json").is_empty());
    // A reader that reads its surface afresh forgets what it met before
    guard.saw("status.json", Unexpected::field("status.json", "season"));
    guard.forget("status.json");
    assert!(guard.unexpected("status.json").is_empty());
    guard.forget("nobody");
    // saw_all says whether any was new
    assert!(guard.saw_all("server.log", [Unexpected::kind("event", "medal"), Unexpected::kind("event", "medal")]));
    assert!(!guard.saw_all("server.log", [Unexpected::kind("event", "medal")]));
}

#[test]
fn what_was_unexpected_is_said_in_plain_words_cut_short_and_on_one_line() {
    assert_eq!(Unexpected::field("status.json", "queue_depth").to_string(), "a field it doesn't know (queue_depth in status.json)");
    assert_eq!(Unexpected::kind("event", "medal").to_string(), "an event it doesn't know (medal)");
    assert_eq!(Unexpected::kind("phase word", "overtime").to_string(), "a phase word it doesn't know (overtime)");
    assert_eq!(Unexpected::shape("status.json's players isn't a list").to_string(), "status.json's players isn't a list");
    assert_eq!(
        Unexpected::unreadable("supervision.json", "not JSON").to_string(),
        "supervision.json it couldn't read (not JSON)"
    );
    let long = "x".repeat(500);
    let Unexpected::Field { field, .. } = Unexpected::field("p", &long) else { panic!() };
    assert_eq!(field.chars().count(), LONGEST + 1);
    let Unexpected::Kind { kind, .. } = Unexpected::kind("event", "a\nb\tc") else { panic!() };
    assert_eq!(kind, "a b c");
}

#[test]
fn known_fields_name_only_the_others() {
    let known = Fields { place: "the players reply", known: &["count", "players"] };
    assert_eq!(known.check(["count", "players"]), vec![]);
    assert_eq!(known.check(["count", "queue", "players"]), vec![Unexpected::field("the players reply", "queue")]);
}

#[test]
fn a_file_caught_mid_write_is_nothing_and_failing_again_and_again_is_said_once() {
    let mut streak = Streak::new(3);
    assert!(!streak.failed());
    streak.read();
    assert!(!streak.failed() && !streak.failed());
    assert!(streak.failed(), "the third in a row");
    assert!(!streak.failed(), "said once");
    let mut one = Streak::new(0);
    assert!(one.failed(), "a streak of none counts at the first");
}

#[test]
fn names_are_listed_as_one_phrase() {
    assert_eq!(listed(&[]), "");
    assert_eq!(listed(&["a"]), "a");
    assert_eq!(listed(&["a", "b"]), "a and b");
    assert_eq!(listed(&["a", "b", "c"]), "a, b and c");
}
