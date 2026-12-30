//! Project writes shared by the library and command tests.

use super::{Project, starter_check};
use ris_core::command::{Command, Tag};
use ris_core::ids::{AgentName, ItemId};
use std::path::Path;

/// A project with default settings in the test's empty directory, whose
/// checks file declares the check `test`, as `ris init` leaves it for a
/// project built with cargo.
pub(crate) fn init(dir: &Path) -> Project {
    Project::init(dir, false, &starter_check::chosen(&["Cargo.toml"])).expect("the project is made")
}

/// A default project with its first phase open.
pub(crate) fn in_phase(dir: &Path) -> Project {
    let p = init(dir);
    open(&p, "the phase");
    p
}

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

/// An item finished by its seat, with evidence put in the project's store.
pub(crate) fn finish(p: &Project, item: ItemId, by: AgentName) {
    let evidence = p.evidence.put(b"check: test\nexit: 0\n").unwrap();
    run(
        p,
        &Command::Done {
            item,
            by,
            evidence: vec![evidence],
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
            further: false,
            by: ris_core::ids::Actor::Person,
        },
    );
}
