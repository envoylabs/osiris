//! The refusal of `ris merge`, against a real store: a project of the
//! test's own, changed through the core's commands as the shell changes
//! it. No process runs and nothing waits.

use std::path::PathBuf;

use ris::project::{CliError, Project};
use ris_core::command::{Command, Tag};
use ris_core::event::Structure;
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::ItemState;

use super::refuse_merge;

/// A project in a directory of the test's own, named in its canonical
/// form, with a phase open and I-1 in it, claimed by rook. Not a git
/// repository: nothing here asks git.
fn project(name: &str) -> Project {
    let dir: PathBuf = std::env::temp_dir().join(format!("ris-work-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let p = Project::init(&dir, false).unwrap();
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
            reworks: None,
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

/// Record `command` in `p`'s log, through the project opened for this
/// write alone, as the shell writes (`cmd::supervise::record`): the
/// project's way to append takes it mutably.
fn run(p: &Project, command: &Command) {
    Project::open(&p.root).unwrap().run(command).unwrap();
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
