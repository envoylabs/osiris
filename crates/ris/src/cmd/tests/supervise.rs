//! The supervisor's step after its looks end, against a real store: a
//! project of the test's own with one seat, whose lock the test owns as
//! a supervisor would. No process runs and nothing waits.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris::supervise::Rule;
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName};

use super::{Ended, Round, after_looks, end_said, ended_said, last_look, owned_said, record};

/// A project in a directory of the test's own, named in its canonical
/// form, with the builder rook and no wait for work, so that nothing is
/// left for a supervisor to do until a seat is brought up.
fn project(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("ris-supervise-last-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    Project::init(&dir, false).unwrap();
    std::fs::write(
        dir.join(".osiris/config.toml"),
        "denylist = [\"example client\"]\ndocs_item = false\n\
         [runner]\nwait_for_work = false\n\
         [agents.rook]\nrole = \"builder\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join(".osiris/runs")).unwrap();
    dir
}

/// The supervisor's lock in the project at `root`, owned by the test.
fn own_lock(root: &Path) -> (PathBuf, std::fs::File) {
    let p = Project::open(root).unwrap();
    let lock = ris::status::supervisor_lock_file(&p);
    let held = ris::lock::own(&lock).unwrap().expect("the lock is free");
    (lock, held)
}

/// The last look, as the supervisor takes it, which first checks that
/// the lock at `lock` is free: a look taken while it is held fails.
fn looks_with_the_lock_free(lock: &Path) -> impl Fn(&Path) -> Result<bool, CliError> + '_ {
    move |root| {
        assert_eq!(
            ris::lock::owned(lock),
            Some(false),
            "the last look is taken only once the lock is let go"
        );
        last_look(root)
    }
}

#[test]
fn a_seat_brought_up_while_the_lock_was_held_has_the_supervisor_carry_on() {
    let root = project("brought-up");
    let (lock, held) = own_lock(&root);
    // The plan to end was made with nothing left; then a `ris up`, seeing
    // the lock held, brought rook up and started no supervisor.
    assert!(!last_look(&root).unwrap());
    record(
        &root,
        &Command::Up {
            seats: vec![AgentName("rook".to_owned())],
            finish: false,
            actor: Actor::Person,
        },
    )
    .unwrap();
    assert_eq!(
        after_looks(held, &root, &looks_with_the_lock_free(&lock)).unwrap(),
        Round::Again
    );
}

/// The supervisor says it started once: the round after a carry-on owns
/// the lock again and says nothing of it.
#[test]
fn only_the_first_round_says_the_supervisor_started() {
    assert_eq!(owned_said(0), Some("supervisor: started"));
    for n in [1, 2, 7] {
        assert_eq!(owned_said(n), None, "round {n}");
    }
}

/// What the supervisor says as it ends, each way, as agents read it.
#[test]
fn the_supervisor_says_how_it_ended_in_words_kept_stable() {
    assert_eq!(
        ended_said(&Round::Another),
        (
            "supervisor: another is alive; this one ends",
            "another supervisor is alive"
        )
    );
    assert_eq!(
        ended_said(&Round::Ended),
        (
            "supervisor: ended: nothing is left that it could do until `ris up`",
            "nothing is left that it could do until `ris up`"
        )
    );
}

/// What came of ending rook: `what`.
fn ended(what: &str) -> Ended {
    (AgentName("rook".to_owned()), what.to_owned())
}

/// A seat that stays to be ended is ended at every look, and each thing
/// that comes of it is said once: at the look it first comes, with the
/// seat and the rule, and not at a look after one it came at.
#[test]
fn what_comes_of_an_end_is_said_at_the_look_it_first_comes() {
    let rook = AgentName("rook".to_owned());
    let said = |came: &[Ended], before: &[Ended]| end_said(&rook, Rule::DownNow, came, before);
    let (agent, work) = (
        ended("its agent ended"),
        ended("`ris done I-1` may still run"),
    );
    let both = [agent.clone(), work.clone()];
    assert_eq!(
        said(&both, &[]).as_deref(),
        Some(
            "rook: its agent ended; `ris done I-1` may still run (brought down at once by the \
             person)"
        )
    );
    // The same at the look after, in whole or in part: nothing is said.
    assert_eq!(said(&both, &both), None);
    assert_eq!(said(std::slice::from_ref(&work), &both), None);
    assert_eq!(said(&[], &both), None);
    // Only what is new is said.
    assert_eq!(
        said(&both, std::slice::from_ref(&agent)).as_deref(),
        Some("rook: `ris done I-1` may still run (brought down at once by the person)")
    );
    // The same words of another seat were not said of this one.
    let other = (AgentName("wren".to_owned()), work.1.clone());
    assert!(said(std::slice::from_ref(&work), &[other]).is_some());
}

#[test]
fn with_nothing_new_the_supervisor_ends_after_its_last_look() {
    let root = project("nothing-new");
    let (lock, held) = own_lock(&root);
    assert_eq!(
        after_looks(held, &root, &looks_with_the_lock_free(&lock)).unwrap(),
        Round::Ended
    );
    // The lock is free once it has ended.
    assert_eq!(ris::lock::owned(&lock), Some(false));
}
