//! The wait for the log against a real store: a project of the test's
//! own, which a second handle on the store writes as another process's
//! command would.

use crate::log_fixture::{add_item, project};
use std::path::Path;
use std::time::Instant;

use super::*;

fn head(root: &Path) -> u64 {
    Project::open(root).unwrap().head().unwrap().0
}

#[test]
fn a_head_already_past_the_point_returns_at_once() {
    let root = project("log-wait-past");
    let seen = head(&root);
    add_item(&root, "something");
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
    let root = project("log-wait-deadline");
    let p = Project::open(&root).unwrap();
    let seen = head(&root);
    assert_eq!(
        past(&p, seen, Some(Instant::now())).unwrap(),
        Moved::Deadline
    );
}

#[test]
fn a_write_by_another_handle_ends_a_wait_with_no_deadline() {
    let root = project("log-wait-write");
    let seen = head(&root);
    let writer = {
        let root = root.clone();
        std::thread::spawn(move || add_item(&root, "something"))
    };
    let p = Project::open(&root).unwrap();
    let moved = past(&p, seen, None).unwrap();
    writer.join().unwrap();
    assert_eq!(moved, Moved::To(seen + 1));
}

#[test]
fn until_past_returns_the_head_a_write_by_another_handle_moved_to() {
    let root = project("log-wait-until");
    let seen = head(&root);
    let writer = {
        let root = root.clone();
        std::thread::spawn(move || add_item(&root, "something"))
    };
    let p = Project::open(&root).unwrap();
    let moved = until_past(&p, seen).unwrap();
    writer.join().unwrap();
    assert_eq!(moved, seen + 1);
}
