//! The wait for the log against a real store: a project of the test's
//! own, which a second handle on the store writes as another process's
//! command would.

use std::path::{Path, PathBuf};
use std::time::Instant;

use ris_core::command::{Command, Tag};

use super::*;

/// A project in a directory of the test's own, named in its canonical
/// form. Not a git repository: the wait asks nothing of git.
fn project(name: &str) -> PathBuf {
    let dir = crate::scratch::dir(&format!("log-wait-{name}"));
    Project::init(&dir, false).unwrap();
    dir
}

/// Add an item with no phase, through a handle of its own on the store.
fn add_item(root: &Path) {
    let p = Project::open(root).unwrap();
    let goal = p.text("goal", "something").unwrap();
    p.run(
        &crate::project::Appended::none(),
        &Command::ItemAdd {
            goal,
            checks: Vec::new(),
            depends_on: Vec::new(),
            tag: Tag::None,
            carries: Vec::new(),
            reworks: ris_core::command::Rework::Unstated,
        },
    )
    .unwrap();
}

fn head(root: &Path) -> u64 {
    Project::open(root).unwrap().head().unwrap().0
}

#[test]
fn a_head_already_past_the_point_returns_at_once() {
    let root = project("past");
    let seen = head(&root);
    add_item(&root);
    let p = Project::open(&root).unwrap();
    // A deadline already passed: only a head read before any wait can
    // say the log moved.
    assert_eq!(
        past(&p, seen, Some(Instant::now())).unwrap(),
        Moved::To(seen + 1)
    );
}

#[test]
fn a_deadline_passed_with_nothing_written_ends_the_wait() {
    let root = project("deadline");
    let p = Project::open(&root).unwrap();
    let seen = head(&root);
    assert_eq!(
        past(&p, seen, Some(Instant::now())).unwrap(),
        Moved::Deadline
    );
}

#[test]
fn a_write_by_another_handle_ends_a_wait_with_no_deadline() {
    let root = project("write");
    let seen = head(&root);
    let writer = {
        let root = root.clone();
        std::thread::spawn(move || add_item(&root))
    };
    let p = Project::open(&root).unwrap();
    let moved = past(&p, seen, None).unwrap();
    writer.join().unwrap();
    assert_eq!(moved, Moved::To(seen + 1));
}

#[test]
fn until_past_returns_the_head_a_write_by_another_handle_moved_to() {
    let root = project("until");
    let seen = head(&root);
    let writer = {
        let root = root.clone();
        std::thread::spawn(move || add_item(&root))
    };
    let p = Project::open(&root).unwrap();
    let moved = until_past(&p, seen).unwrap();
    writer.join().unwrap();
    assert_eq!(moved, seen + 1);
}
