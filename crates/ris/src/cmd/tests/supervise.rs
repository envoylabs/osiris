//! The supervisor's step after its looks end, against a real store: a
//! project of the test's own with one seat, whose lock the test owns as
//! a supervisor would. No process runs and nothing waits.

use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris_core::command::Command;
use ris_core::ids::{Actor, AgentName};

use super::{Round, after_looks, last_look, record};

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
            actor: Actor::Person,
        },
    )
    .unwrap();
    assert_eq!(
        after_looks(held, &root, &looks_with_the_lock_free(&lock)).unwrap(),
        Round::Again
    );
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
