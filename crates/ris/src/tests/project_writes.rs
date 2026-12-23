//! Project writes shared by the library and command tests.

use super::Project;
use ris_core::command::{Command, Tag};

/// Write a project settings file and reopen the project with those settings.
pub(crate) fn with_file(p: &Project, file: &str, contents: &str) -> Project {
    std::fs::write(p.root.join(".osiris").join(file), contents).unwrap();
    Project::open(&p.root).unwrap()
}

/// Record a standalone command in the project's log.
pub(crate) fn run(p: &Project, command: &Command) {
    p.run(command).expect("the command applies");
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
    add_for(p, goal, Tag::Open);
}

/// `ris item add <goal>` in `p`, tagged as `tag` says.
pub(crate) fn add_for(p: &Project, goal: &str, tag: Tag) {
    let goal = p.text("goal", goal).unwrap();
    run(
        p,
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    );
}
