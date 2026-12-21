//! What the catch-up before a person's command says while work runs
//! apart from its command, and which work it counts as running, against
//! a project directory of the test's own.

use std::fs::{self, File};
use std::path::PathBuf;

use super::*;
use crate::work::{self, Kind};

/// A project directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(&dir).unwrap()
}

fn item(n: u64) -> ItemId {
    format!("I-{n}").parse().unwrap()
}

/// The work of `kind` on `item` made to stand as its worker running: its
/// `out` file locked as a worker's own descriptor holds it. A test ends
/// the work with [`crate::lock::let_go`], not by dropping the returned
/// file: the lock can outlive the close.
fn worker(root: &std::path::Path, of: ItemId, kind: Kind) -> File {
    let dir = work::dir(root, of, kind);
    fs::create_dir_all(&dir).unwrap();
    let out = File::create(dir.join("out")).unwrap();
    out.lock().unwrap();
    out
}

/// The work of `kind` on `item` made to stand as ended with code 0.
fn ended(root: &std::path::Path, of: ItemId, kind: Kind) {
    let dir = work::dir(root, of, kind);
    fs::create_dir_all(&dir).unwrap();
    File::create(dir.join("out")).unwrap();
    work::ended(&dir, 0).unwrap();
}

#[test]
fn nothing_running_lets_the_build_be_installed() {
    let full = "0123456789abcdef0123";
    assert_eq!(waits(item(4), full, &[]), None);
    assert_eq!(installed_under(&[]), None);
}

#[test]
fn work_running_holds_the_build_back_and_names_the_items() {
    let full = "0123456789abcdef0123";
    let line = waits(item(4), full, &[item(7), item(9)]).unwrap();
    assert!(
        line.contains("0123456789ab (I-4, the last merge)"),
        "{line}"
    );
    assert!(line.contains("running for I-7, I-9"), "{line}");
    assert!(line.contains("`ris install`"), "{line}");
    assert!(!line.contains(full), "the commit is shown short: {line}");
    let line = installed_under(&[item(7)]).unwrap();
    assert!(line.contains("running for I-7 go on"), "{line}");
}

#[test]
fn the_work_running_is_each_item_once_and_never_work_that_ended() {
    let root = scratch("running");
    assert_eq!(running_items(&root), Vec::<ItemId>::new());
    let _done = worker(&root, item(3), Kind::Done);
    let _merge = worker(&root, item(3), Kind::Merge);
    let other = worker(&root, item(12), Kind::Done);
    ended(&root, item(5), Kind::Done);
    assert_eq!(running_items(&root), vec![item(3), item(12)]);
    // Unlocked and not only closed, since the lock is looked at at once
    // (`crate::lock::let_go` says why).
    crate::lock::let_go(other).unwrap();
    assert_eq!(running_items(&root), vec![item(3)]);
    let _ = fs::remove_dir_all(&root);
}
