//! What `ris action raise`, `done` and `check` give back, and what the
//! person's check-in does with an action's check, against a real store
//! (`cmd::own`). Who may do each to an action is the core's and is
//! tested there.

use ris::project::{Appended, CliError, Project};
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
    let p = own::project("action-raise");
    open(&p, "actions");
    add(&p, "the runner");
    add(&p, "go");
    let before = p.load().unwrap().log.len();
    let blocks = [ItemId(1)];
    let informs = [ItemId(2)];
    for with in [None, Some("true")] {
        let refused = raise(
            &p,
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
        &p,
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
    let out = done(&p, &Actor::Person, ActionId(1), &[], Some("rook added")).unwrap();
    assert_eq!(out.text, "A-1 done; ready again: I-1");
}

/// A check the person gives an action that does not pass yet leaves it
/// open; a seat's check-in runs no check; the person's next check-in,
/// once it passes, closes the action with the check's output as its
/// evidence and frees the item it blocked, and the one after has
/// nothing to run.
#[test]
fn an_action_s_check_closes_it_at_the_person_s_check_in_once_it_passes() {
    let p = own::project("action-check");
    open(&p, "checks");
    add(&p, "needs the seat");
    let a = ActionId(1);
    raise(
        &p,
        &Actor::Person,
        "add rook",
        "rook is in the config",
        &[ItemId(1)],
        &[],
        None,
    )
    .unwrap();
    let refused = check(&p, &heron(), a, "true").err();
    assert!(
        matches!(
            refused,
            Some(CliError::Refused(Refusal::ActionIsForThePerson(id))) if id == a
        ),
        "{refused:?}"
    );

    let out = check(&p, &Actor::Person, a, "test -f rook").unwrap();
    assert_eq!(out.text, "A-1: its check does not pass yet");

    std::fs::write(p.root.join("rook"), "").unwrap();
    let (closed, appended) = close_checked(&p, &Appended::none(), &heron()).unwrap();
    assert!(closed.is_empty());
    assert_eq!(appended, Appended::none());
    assert_eq!(p.load().unwrap().state.actions[&a].state, ActionState::Open);

    // The person's summary runs the checks first and opens with what
    // they did.
    let summary = crate::cmd::view::summary(&p, &Actor::Person, false, Styling::PLAIN).unwrap();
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
    let inbox = crate::cmd::message::inbox(&p, &Actor::Person, false, Styling::PLAIN).unwrap();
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
    let p = Project::open(&made.root).unwrap();
    open(&p, "slow checks");
    raise(
        &p,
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
    let out = check(&p, &Actor::Person, ActionId(1), "sleep 30").unwrap();
    assert_eq!(
        out.text,
        "A-1: its check ran past 1s, so it does not pass yet"
    );
    assert_eq!(
        p.load().unwrap().state.actions[&ActionId(1)].state,
        ActionState::Open
    );
    // The person's summary runs it again and says the same.
    let summary = crate::cmd::view::summary(&p, &Actor::Person, false, Styling::PLAIN).unwrap();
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
    let p = Project::open(&made.root).unwrap();
    open(&p, "outcomes");
    let raised = ["true", "false", "sleep 30"].map(|c| {
        raise(
            &p,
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
    let (runs, _) = close_checked(&p, &Appended::none(), &Actor::Person).unwrap();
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

/// A raise with a check writes the raise and then the check, and `ris
/// action check` writes the check and then reads the log to run it:
/// what follows the first write is done by a process that has appended.
/// Where a newer ris writes in between, each stops naming its first
/// write, and is not handed over to be run from its start.
#[test]
fn a_raise_with_a_check_and_a_check_given_carry_what_they_appended() {
    let p = own::project("action-raise-appended");
    open(&p, "actions");
    own::newer_writes_after(&p, "action_raised");
    let raised = raise(
        &p,
        &Actor::Person,
        "add rook",
        "rook is in the config",
        &[],
        &[],
        Some("true"),
    );
    own::stopped_having_appended(raised, &["action_raised"]);

    let p = own::project("action-check-appended");
    open(&p, "actions");
    let none: [ItemId; 0] = [];
    raise(
        &p,
        &Actor::Person,
        "add rook",
        "it is there",
        &none,
        &none,
        None,
    )
    .unwrap();
    own::newer_writes_after(&p, "action_check_set");
    let checked = check(&p, &Actor::Person, ActionId(1), "true");
    own::stopped_having_appended(checked, &["action_check_set"]);
}

/// The person's `ris summary`, `ris inbox` and `ris up` run the checks
/// of the open actions and then read the log. Where a check has closed
/// its action and a newer ris has written since, each stops naming the
/// close: its read was given what the checks appended.
#[test]
fn the_person_s_check_in_reads_on_as_a_process_that_has_appended() {
    type CheckIn = fn(&Project) -> Result<ris::render::Output, CliError>;
    let check_ins: [(&str, CheckIn); 3] = [
        ("summary", |p| {
            crate::cmd::view::summary(p, &Actor::Person, false, Styling::PLAIN)
        }),
        ("inbox", |p| {
            crate::cmd::message::inbox(p, &Actor::Person, false, Styling::PLAIN)
        }),
        ("up", |p| crate::cmd::up::up(p, &Actor::Person, &[], false)),
    ];
    for (name, check_in) in check_ins {
        // No seat: `ris up` then looks for no agent tool on the machine.
        let p = own::seated(&own::project(&format!("check-in-{name}")), "");
        open(&p, "checks");
        raise(
            &p,
            &Actor::Person,
            "add rook",
            "rook is in the config",
            &[],
            &[],
            Some("true"),
        )
        .unwrap();
        own::newer_writes_after(&p, "action_done");
        own::stopped_having_appended(check_in(&p), &["action_done"]);
    }
}
