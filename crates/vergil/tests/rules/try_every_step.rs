//! The editors' audit (V3, the window's audit reported for Vergil, 29 December 2026): **Try it** and **Send it once**
//! for every THEN kind, through Vergil with its test console. Try it says what each would do and sends nothing; Send it
//! once sends exactly that as a test run whose every step comes to something; neither panics on a step's fields left
//! empty (each optional one none, a message whose placeholders fill to nothing). A kind added without a case here fails
//! to compile (the match below has no `_` arm), and one with a case but no sample fails the test.

use std::collections::BTreeSet;

use vergil::event_rules::{Change, Condition, Counter, CounterOf, EventRule, Game, Place, Reset, Silence, Someone, Step, Trigger, Voice, Where, Whom, lines};
use vergil::{Book, Rank, RuleAnswer, RuleBy, RuleEdit};

use crate::editors_audit::step_case;
use crate::world::*;

const STAFF: &str = "123456789012345678";

/// The trigger and conditions a step needs to be kept: a player for a step on one (a condition about them for one that
/// acts on them, safety 2), a call at the gate for its answer, a vote for one on a vote or its target.
fn rule_for(step: &Step) -> (Trigger, Vec<Condition>) {
    let about_player = || vec![Condition::Not { condition: Box::new(Condition::PlayerId { ids: vec!["f".repeat(64)] }) }];
    match step {
        Step::Kick { .. } | Step::KickFor { .. } | Step::Mute { .. } | Step::MovePlayer { .. } | Step::StartVote { .. } => (Trigger::Join, about_player()),
        Step::AllowVote | Step::DenyVote { .. } => (Trigger::VoteGate { subject: Some("kick".into()) }, Vec::new()),
        Step::CancelVote | Step::PassVote | Step::Mark { .. } | Step::Unmark { .. } => (Trigger::Vote { subject: Some("kick".into()) }, Vec::new()),
        Step::Say { .. }
        | Step::SayInTurn { .. }
        | Step::TellPlayer { .. }
        | Step::TellStaff { .. }
        | Step::Shuffle
        | Step::Wait { .. }
        | Step::Post { .. }
        | Step::SayRandom { .. }
        | Step::Note { .. }
        | Step::Balance
        | Step::Voice { .. }
        | Step::Count { .. }
        | Step::Poll { .. }
        | Step::Dm { .. }
        | Step::NextMap { .. }
        | Step::QueueAdd { .. }
        | Step::QueueClear
        | Step::Load { .. }
        | Step::Next
        | Step::Replay
        | Step::EndRound
        | Step::EndGame
        | Step::Forge { .. }
        | Step::ServerName { .. }
        | Step::MaxPing { .. }
        | Step::TeamCount { .. }
        | Step::Joins { .. }
        | Step::Weight { .. }
        | Step::SaveState
        | Step::SaveForge { .. }
        | Step::RestartWhenEmpty
        | Step::RestartAfterGame
        | Step::Panel { .. }
        | Step::PanelUpdate { .. }
        | Step::PanelHide { .. } => (Trigger::Join, Vec::new()),
    }
}

/// Every kind, its optional fields left empty, and messages whose placeholders fill to nothing on a join (a vote's
/// target, a kill's victim).
fn samples() -> Vec<Step> {
    let nothing = "{target}{victim}".to_owned();
    let game = || Game { map: "Guardian".into(), mode: Some("Slayer".into()) };
    let counter = Counter { name: "tried".into(), of: CounterOf::Each(Someone::Player), reset: Reset::Never };
    vec![
        Step::Say { to: Where::Here, text: nothing.clone(), color: None },
        Step::Say { to: Where::Every, text: "hi {player}".into(), color: Some("#33aaff".into()) },
        Step::SayInTurn { to: Where::Others, texts: vec![nothing.clone()] },
        Step::TellPlayer { text: nothing.clone() },
        Step::TellStaff { rank: Rank::Faculty, place: Place::Others, text: nothing.clone() },
        Step::CancelVote,
        Step::Shuffle,
        Step::MovePlayer { team: "blue".into() },
        Step::Wait { seconds: 1 },
        Step::Post { channel: STAFF.into(), text: nothing.clone() },
        Step::Kick { reason: nothing.clone() },
        Step::KickFor { seconds: 60, reason: nothing.clone() },
        Step::Mute { silence: Silence::Voice, seconds: None, reason: nothing.clone() },
        Step::SayRandom { to: Where::Here, texts: vec![nothing.clone(), nothing.clone()] },
        Step::Note { text: nothing.clone() },
        Step::Balance,
        Step::Voice { voice: Voice::Global, on: false, minutes: None },
        Step::Count { counter: counter.clone(), change: Change::By(1) },
        Step::Mark { mark: "tried".into(), whom: Whom::pair(Someone::Player, Someone::Target), seconds: None, here: false },
        Step::Unmark { mark: "tried".into(), whom: Whom::one(Someone::Target), here: true },
        Step::Poll { seconds: 10, question: nothing.clone(), answers: vec![nothing.clone(), "{victim}".into()] },
        Step::Dm { text: nothing.clone() },
        Step::AllowVote,
        Step::DenyVote { reason: nothing.clone() },
        Step::StartVote { vote: "kick".into() },
        Step::PassVote,
        Step::NextMap { game: None },
        Step::QueueAdd { game: Game { map: "Guardian".into(), mode: None } },
        Step::QueueClear,
        Step::Load { game: game() },
        Step::Next,
        Step::Replay,
        Step::EndRound,
        Step::EndGame,
        Step::Forge { switch: "gravity".into(), value: "off".into() },
        Step::ServerName { text: nothing.clone() },
        Step::MaxPing { ms: None },
        Step::TeamCount { teams: 2 },
        Step::Joins { open: true },
        Step::Weight { of: "map".into(), name: "Guardian".into(), mode: None, weight: None },
        Step::SaveState,
        Step::SaveForge { name: None },
        Step::RestartWhenEmpty,
        Step::RestartAfterGame,
        Step::Panel { id: "tried".into(), title: nothing.clone(), lines: vec![], buttons: vec![], progress: None, slot: None, color: None, timeout: None },
        Step::Panel {
            id: "full".into(),
            title: "T".into(),
            lines: vec![nothing.clone()],
            buttons: vec!["{victim}".into()],
            progress: Some("{count:tried}".into()),
            slot: Some("top".into()),
            color: Some("off".into()),
            timeout: Some(0),
        },
        Step::PanelUpdate { id: "tried".into(), lines: vec![], buttons: vec![], progress: Some("off".into()), slot: None, color: None, timeout: None },
        Step::PanelHide { id: "tried".into() },
    ]
}

fn edit(w: &mut World, edit: RuleEdit) -> RuleAnswer {
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &w.files };
    let answer = w.vergil.rule_edit(&cx, edit, &RuleBy::host(), &[(STAFF.to_owned(), "staff".to_owned())]);
    w.settle();
    answer
}

#[test]
fn try_it_and_send_it_once_work_for_every_then_kind_and_neither_panics_on_empty_fields() {
    let kinds: BTreeSet<&str> = samples().iter().map(step_case).collect();
    assert_eq!(kinds, lines::STEPS.iter().copied().collect(), "a THEN kind with no sample, or one the lines don't list");
    let mut w = World::new();
    w.server(ALPHA);
    w.server(BRAVO);
    w.version(ALPHA, Some("0.10.15"));
    w.consoles.get_mut(&ALPHA).unwrap().forge = true;
    w.join(ALPHA, 1, "Ann", &id('a'));
    for step in samples() {
        let kind = step.kind();
        let (when, only_if) = rule_for(&step);
        let mut rule = EventRule::new(&format!("Each {kind}"), when, vec![step.clone()]);
        rule.only_if = only_if;
        let saved = edit(&mut w, RuleEdit::Save { rule });
        assert!(saved.ok, "{kind}: {}", saved.message);
        let id = saved.saved.unwrap();
        // Try it: what it would do, in words, nothing sent
        w.clear();
        let before = (w.restarts.len(), w.posts.len(), w.dms.len());
        let tried = edit(&mut w, RuleEdit::Try { rule: id, server: ALPHA });
        assert!(tried.ok, "{kind}: {}", tried.message);
        let tried = tried.tried.unwrap();
        assert!(!tried.said.is_empty() && tried.said.iter().all(|l| !l.trim().is_empty()), "{kind}: {:?}", tried.said);
        assert!(w.sent.is_empty() && (w.restarts.len(), w.posts.len(), w.dms.len()) == before, "{kind}: Try it sent {:?}", w.sent_to(ALPHA));
        // Send it once: exactly that, a test run whose every step comes to something
        let sent = edit(&mut w, RuleEdit::Send { trial: tried.trial });
        assert!(sent.ok && sent.message.contains("was sent once on Alpha"), "{kind}: {}", sent.message);
        w.advance(2);
        let (how, result): (String, String) =
            w.db.conn().query_row("SELECT how, result FROM event_rule_runs WHERE rule = ?1 ORDER BY id DESC LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(how, "test", "{kind}");
        // Each step's outcome in, none left "under way" (nor written as it stood an hour on)
        assert!(result != "under way" && !result.split("; ").any(|part| part.ends_with(": under way") || part.ends_with(": no word of it")), "{kind}: {result}");
        // What fills to nothing is never sent as an empty line
        assert!(w.sent.iter().filter(|(_, l)| ["say", "tell"].contains(&l.word.as_str())).all(|(_, l)| l.args.last().is_some_and(|a| !a.trim().is_empty())), "{kind}: {:?}", w.sent_to(ALPHA));
        // Nor a panel's title, line or label (the server refuses the whole panel for one: seen on 0.10.15)
        let blank = |a: &String| ["line:", "button:"].iter().any(|p| a.strip_prefix(p).is_some_and(|t| t.trim().is_empty()));
        assert!(
            w.sent.iter().filter(|(_, l)| l.word == "panel").all(|(_, l)| !(l.args[0] == "show" && l.args.get(2).is_none_or(|t| t.trim().is_empty())) && !l.args.iter().any(blank)),
            "{kind}: {:?}",
            w.sent_to(ALPHA)
        );
    }
}
