//! The refusal of `ris merge`, against a real store: a project of the
//! test's own, changed through the core's commands as the shell changes
//! it. No process runs and nothing waits.

use ris::project::{CliError, Project};
use ris_core::command::{Command, Tag};
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::ItemState;

use super::{handed_said, landed, merge_said, refuse_merge};
use crate::cmd::own::{self, run};

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open and I-1 in it, claimed by rook. Not a git
/// repository: nothing here asks git.
fn project(name: &str) -> Project {
    let p = own::project(&format!("work-{name}"));
    let goal = p.text("goal", "the phase").unwrap();
    run(
        &p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    );
    let goal = p.text("goal", "an item").unwrap();
    run(
        &p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    );
    run(
        &p,
        &Command::Claim {
            item: ItemId(1),
            agent: rook(),
        },
    );
    p
}

fn rook() -> AgentName {
    AgentName("rook".to_owned())
}

/// I-1, finished by rook, with evidence put in the project's store.
fn finish(p: &Project) {
    let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
    run(
        p,
        &Command::Done {
            item: ItemId(1),
            by: rook(),
            evidence: vec![evidence],
        },
    );
}

/// The worker of `ris done` makes the item done after `ris merge` loaded
/// the log with it claimed: the refusal is given on the state loaded,
/// and nothing is written, so the log records no merge.
#[test]
fn a_merge_refused_on_a_state_loaded_before_the_item_was_done_records_no_merge() {
    let p = project("stale");
    let loaded = p.load().unwrap();
    finish(&p);
    let refused = refuse_merge(&loaded, &Actor::Person, ItemId(1));
    assert!(matches!(refused, Err(CliError::Refused(_))), "{refused:?}");
    let now = p.load().unwrap();
    assert!(
        !now.log
            .iter()
            .any(|e| matches!(e.structure, Structure::ItemMerged { .. })),
        "a refusal recorded a merge"
    );
    assert!(matches!(
        now.state.items[&ItemId(1)].state,
        ItemState::Done { .. }
    ));
}

/// `ris done` says the item is handed over and its work started, or that
/// the work runs already where it was handed over before, and its data
/// says which.
#[test]
fn done_says_whether_it_started_the_work_or_found_it_running() {
    let started = handed_said(ItemId(1), "0123456789abcdef", true, false);
    assert!(
        started.text.starts_with(
            "I-1 handed over at 0123456789ab: ris runs its checks on it, then its merge when its \
             turn comes\n"
        ),
        "{}",
        started.text
    );
    assert_eq!(started.json["started"], true);
    let again = handed_said(ItemId(1), "0123456789abcdef", false, false);
    assert!(
        again
            .text
            .contains(": its work is running already, and goes on\n"),
        "{}",
        again.text
    );
    assert_eq!(again.json["started"], false);
    // A seat paused at its commit is told its merge waits for `ris up`.
    let paused = handed_said(ItemId(1), "0123456789abcdef", true, true);
    assert!(
        paused.text.contains(
            "then its merge when its turn comes; you are paused at your commit, so its merge \
             waits for `ris up`\n"
        ),
        "{}",
        paused.text
    );
    assert!(!started.text.contains("paused"), "{}", started.text);
}

/// `ris merge` says the merge is in the line when it starts it, and once
/// the log records the merge, gives the merge.
#[test]
fn merge_says_its_merge_is_in_the_line_and_once_landed_where() {
    let said = merge_said(ItemId(1), true, &Actor::Person);
    assert!(
        said.text.starts_with("I-1: its merge is in the line"),
        "{}",
        said.text
    );
    let p = project("landed");
    assert!(landed(&p.load().unwrap(), ItemId(1)).is_none());
    finish(&p);
    run(
        &p,
        &Command::Merge {
            item: ItemId(1),
            commit: ris_core::ids::CommitHash("abc123".to_owned()),
        },
    );
    let landed = landed(&p.load().unwrap(), ItemId(1)).expect("the merge the log records");
    assert_eq!(landed.text, "I-1 merged at abc123");
}

/// On the state as it is, a claimed item's merge is refused and a done
/// item's is let start, by the person or by the seat.
#[test]
fn a_merge_is_refused_only_while_the_item_is_not_done() {
    let p = project("fresh");
    let claimed = refuse_merge(&p.load().unwrap(), &Actor::Person, ItemId(1));
    assert!(matches!(claimed, Err(CliError::Refused(_))), "{claimed:?}");
    finish(&p);
    let l = p.load().unwrap();
    assert!(refuse_merge(&l, &Actor::Person, ItemId(1)).is_ok());
    assert!(refuse_merge(&l, &Actor::Agent(rook()), ItemId(1)).is_ok());
}
