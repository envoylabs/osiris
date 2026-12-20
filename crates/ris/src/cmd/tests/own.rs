//! A project of a test's own, against a real store, for a test that
//! calls a command's function. No process runs: the log is changed
//! through the core's commands, as the shell changes it.

use std::path::PathBuf;

use ris::project::Project;
use ris_core::command::{Command, Tag};

/// A new project in a directory of the test's own, named in its
/// canonical form. `name` is the test's, and no other test's in this
/// program. Not a git repository: a test that asks git makes it one.
pub(crate) fn project(name: &str) -> Project {
    Project::init(&dir(name), false).expect("the project is made")
}

/// An empty directory of the test's own, named in its canonical form,
/// for a test that makes what is in it. `name` is as for [`project`].
pub(crate) fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-own-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test's directory is made");
    std::fs::canonicalize(&dir).expect("the directory has a canonical name")
}

/// Record `command` in `p`'s log, through the project opened for this
/// write alone, as the shell writes (`cmd::supervise::record`): the
/// project's way to append takes it mutably.
pub(crate) fn run(p: &Project, command: &Command) {
    Project::open(&p.root)
        .expect("the project opens")
        .run(command)
        .expect("the command applies");
}

/// `ris phase open <goal>` in `p`.
pub(crate) fn open(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::PhaseOpen {
            goal,
            move_on: false,
            branch: None,
        },
    );
}

/// `ris item add <goal>` in `p`, in the open phase.
pub(crate) fn add(p: &Project, goal: &str) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::Open,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    );
}
