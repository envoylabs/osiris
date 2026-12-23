//! What `ris action raise`, `done` and `check` give back, and what the
//! person's check-in does with an action's check, against a real store
//! (`cmd::own`). Who may do each to an action is the core's and is
//! tested there.

use ris::project::{CliError, Project};
use ris::style::Styling;
use ris_core::Refusal;
use ris_core::ids::{ActionId, Actor, AgentName, ItemId};
use ris_core::primitives::{ActionState, ItemState};

use super::{Checked, Outcome, check, close_checked, done, raise};
use crate::cmd::own::{self, add, open};

fn heron() -> Actor {
    Actor::Agent(AgentName("heron".to_owned()))
}

/// A seat cannot raise an action, with a check or without, and nothing
/// is written; the person's raise names what it sets aside, and the
/// person's done names what is ready again.
#[test]
fn only_the_person_raises_an_action_and_done_names_what_is_ready_again() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("action-raise");
    open(&p, "actions");
    add(&p, "the runner");
    add(&p, "go");
    let before = p.load().unwrap().log.len();
    let blocks = [ItemId(1)];
    let informs = [ItemId(2)];
    for with in [None, Some("true")] {
        let refused = raise(
            &mut p,
            &heron(),
            "add a builder seat",
            "ris status lists it",
            &blocks,
            &informs,
            with,
        )
        .err();
        assert!(
            matches!(
                refused,
                Some(CliError::Refused(Refusal::RaiseActionIsForThePerson))
            ),
            "{refused:?}"
        );
    }
    assert_eq!(p.load().unwrap().log.len(), before, "nothing is written");

    let out = raise(
        &mut p,
        &Actor::Person,
        "add a builder seat",
        "ris status lists it",
        &blocks,
        &informs,
        None,
    )
    .unwrap();
    assert_eq!(
        out.text,
        "A-1 raised for the person; I-1 set aside until it is done"
    );
    let out = done(&mut p, &Actor::Person, ActionId(1), &[], Some("rook added")).unwrap();
    assert_eq!(out.text, "A-1 done; ready again: I-1");
}

/// A check the person gives an action that does not pass yet leaves it
/// open; a seat's check-in runs no check; the person's next check-in,
/// once it passes, closes the action with the check's output as its
/// evidence and frees the item it blocked, and the one after has
/// nothing to run.
#[test]
fn an_action_s_check_closes_it_at_the_person_s_check_in_once_it_passes() {
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = own::project("action-check");
    open(&p, "checks");
    add(&p, "needs the seat");
    let a = ActionId(1);
    raise(
        &mut p,
        &Actor::Person,
        "add rook",
        "rook is in the config",
        &[ItemId(1)],
        &[],
        None,
    )
    .unwrap();
    let refused = check(&mut p, &heron(), a, "true").err();
    assert!(
        matches!(
            refused,
            Some(CliError::Refused(Refusal::ActionIsForThePerson(id))) if id == a
        ),
        "{refused:?}"
    );

    let out = check(&mut p, &Actor::Person, a, "test -f rook").unwrap();
    assert_eq!(out.text, "A-1: its check does not pass yet");

    std::fs::write(p.root.join("rook"), "").unwrap();
    assert!(close_checked(&mut p, &heron()).unwrap().is_empty());
    assert_eq!(p.load().unwrap().state.actions[&a].state, ActionState::Open);

    // The person's summary runs the checks first and opens with what
    // they did.
    let summary = crate::cmd::view::summary(&mut p, &Actor::Person, false, Styling::PLAIN).unwrap();
    assert!(
        summary
            .text
            .starts_with("A-1 closed itself: its check passed"),
        "{}",
        summary.text
    );
    let l = p.load().unwrap();
    match &l.state.actions[&a].state {
        ActionState::Done { at, evidence } => {
            assert_eq!(evidence.len(), 1);
            assert_eq!(l.log_text(*at, "note"), Some("closed by its check"));
        }
        ActionState::Open => panic!("A-1 is still open"),
    }
    assert_eq!(l.state.items[&ItemId(1)].state, ItemState::Ready);
    // The person's inbox runs them too, and finds nothing more to run.
    let inbox = crate::cmd::message::inbox(&mut p, &Actor::Person, false, Styling::PLAIN).unwrap();
    assert_eq!(
        inbox.json["checks"],
        serde_json::json!([]),
        "{}",
        inbox.json
    );
}

/// A check that runs past the configured limit is stopped, with no fault
/// in stopping it, and counts as not passing yet. That what it started
/// goes with it is `checks::run_limited`'s, tested in `tests/checks.rs`.
#[test]
fn a_check_that_runs_past_its_limit_does_not_pass_yet() {
    let made = own::project("action-slow");
    let config = made.root.join(".osiris/config.toml");
    std::fs::write(
        &config,
        std::fs::read_to_string(&config)
            .unwrap()
            .replace("denylist = []", "denylist = []\naction_check_seconds = 1"),
    )
    .unwrap();
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = Project::open(&made.root).unwrap();
    open(&p, "slow checks");
    raise(
        &mut p,
        &Actor::Person,
        "wait for it",
        "it comes",
        &[],
        &[],
        None,
    )
    .unwrap();
    // The check waits out the one second limit, which is the length
    // under test; the command would run far past it.
    let out = check(&mut p, &Actor::Person, ActionId(1), "sleep 30").unwrap();
    assert_eq!(
        out.text,
        "A-1: its check ran past 1s, so it does not pass yet"
    );
    assert_eq!(
        p.load().unwrap().state.actions[&ActionId(1)].state,
        ActionState::Open
    );
    // The person's summary runs it again and says the same.
    let summary = crate::cmd::view::summary(&mut p, &Actor::Person, false, Styling::PLAIN).unwrap();
    assert!(
        summary
            .text
            .contains("A-1: its check ran past 1s, so it does not pass yet"),
        "{}",
        summary.text
    );
}

/// Each check's outcome is given back as a value beside its line: one
/// that passes closes its action, one that fails does not pass yet, and
/// one that runs past the limit is stopped and does not pass yet.
#[test]
fn close_checked_gives_each_outcome_as_its_value() {
    let made = own::project("action-outcomes");
    let config = made.root.join(".osiris/config.toml");
    std::fs::write(
        &config,
        std::fs::read_to_string(&config)
            .unwrap()
            .replace("denylist = []", "denylist = []\naction_check_seconds = 1"),
    )
    .unwrap();
    // Mutable by interface: `ris_core::store::Store::append` takes the
    // store through `&mut self`, so a command that writes takes its
    // project so.
    let mut p = Project::open(&made.root).unwrap();
    open(&p, "outcomes");
    let raised = ["true", "false", "sleep 30"].map(|c| {
        raise(
            &mut p,
            &Actor::Person,
            "wait for it",
            "it comes",
            &[],
            &[],
            Some(c),
        )
        .map(|out| out.text)
        .unwrap()
    });
    assert_eq!(raised[2], "A-3 raised for the person");
    // The third check waits out the one second limit, which is the
    // length under test; the command would run far past it.
    let runs = close_checked(&mut p, &Actor::Person).unwrap();
    assert_eq!(
        runs,
        vec![
            Checked {
                outcome: Outcome::Closed,
                line: "A-1 closed itself: its check passed".to_owned(),
            },
            Checked {
                outcome: Outcome::NotYet,
                line: "A-2: its check does not pass yet".to_owned(),
            },
            Checked {
                outcome: Outcome::PastLimit,
                line: "A-3: its check ran past 1s, so it does not pass yet".to_owned(),
            },
        ]
    );
}
