//! The wait on files and directories, against directories of the
//! test's own.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

use super::*;

/// A directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-wake-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

/// How long a test waits for a notice before it fails. It bounds a hang
/// and measures no speed: a notice comes in well under a second, and a
/// loaded machine is given far longer.
const BOUND: Duration = Duration::from_secs(30);

/// Wait on `change` until a notice comes, failing at [`BOUND`]: a
/// notice and not the slow re-check behind it, so this shows that the
/// system's notices reach the wait.
fn noticed(change: &Change, what: &str) {
    let until = Instant::now() + BOUND;
    loop {
        match change.wait(Some(until)) {
            Woke::Changed => return,
            Woke::Recheck => {}
            Woke::Deadline => panic!("no notice of {what} within {BOUND:?}"),
        }
    }
}

fn append(path: &std::path::Path, text: &str) {
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

#[test]
fn a_file_added_to_a_followed_directory_is_noticed() {
    let dir = scratch("added");
    let change = Change::watch(std::slice::from_ref(&dir));
    std::fs::write(dir.join("new"), "x").unwrap();
    noticed(&change, "a file added");
}

/// A write to a followed file that was there before the wait is
/// noticed: a run appends its output to its file so. The store's own
/// files are never followed; an append to the log reaches a wait as a
/// file put in place in the followed directory ([`log_moved`]).
#[test]
fn a_write_to_a_followed_file_is_noticed() {
    let dir = scratch("written");
    let file = dir.join("log");
    std::fs::write(&file, "first").unwrap();
    let change = Change::watch(&[dir, file.clone()]);
    append(&file, " more");
    noticed(&change, "an append");
}

/// Whether the watcher of `change` holds a watch on `path` now.
fn holds(change: &Change, path: &std::path::Path) -> bool {
    let watcher = change.watcher.as_ref().expect("the system gives a watcher");
    let held = watcher.borrow().watched_paths().unwrap();
    held.iter().any(|h| h.path == path)
}

/// A followed directory not there when the wait began is watched from
/// the first wake after it is made, and stays watched at the wakes
/// after that. What the watcher holds is asserted, and no notice's
/// timing: behind a missing watch the slow re-check would still wake
/// the wait.
#[test]
fn a_followed_directory_made_later_is_watched() {
    let dir = scratch("dir-later").join("runs");
    let change = Change::watch(std::slice::from_ref(&dir));
    assert!(!holds(&change, &dir), "nothing is there to watch yet");
    std::fs::create_dir_all(&dir).unwrap();
    change.renew();
    assert!(holds(&change, &dir), "watched once it is there");
    change.renew();
    assert!(holds(&change, &dir), "and left watched");
    std::fs::write(dir.join("run"), "x").unwrap();
    noticed(&change, "a file added to the directory made later");
}

/// A path followed after the subscription was made is watched at once.
#[test]
fn a_path_followed_later_is_watched() {
    let dir = scratch("followed-later");
    let file = dir.join("run");
    std::fs::write(&file, "first").unwrap();
    let change = Change::watch(&[dir]);
    change.follow(&file);
    assert!(holds(&change, &file));
    append(&file, " more");
    noticed(&change, "an append to the file followed later");
}

/// A followed file not there when the wait began, and one removed and
/// made again, are watched from the next wake on.
#[test]
fn a_followed_file_made_later_or_made_again_is_noticed() {
    let dir = scratch("later");
    let file = dir.join("wal");
    let change = Change::watch(&[dir, file.clone()]);
    append(&file, "made");
    noticed(&change, "the file being made");
    append(&file, " grown");
    noticed(&change, "a write to the file made later");
    std::fs::remove_file(&file).unwrap();
    noticed(&change, "the file removed");
    append(&file, "again");
    noticed(&change, "the file made again");
    append(&file, " and grown");
    noticed(&change, "a write to the file made again");
}

/// With nothing changing, a wait with a deadline ends at the deadline,
/// having checked its condition at least once. The deadline's length is
/// what this checks, so the test waits it out.
#[test]
fn with_nothing_changing_a_wait_ends_at_its_deadline() {
    let dir = scratch("deadline");
    let checks = AtomicUsize::new(0);
    let wait = Duration::from_millis(300);
    let started = Instant::now();
    let got = until(&[dir], Some(started + wait), || {
        checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(None::<()>)
    })
    .unwrap();
    assert_eq!(got, None);
    assert!(started.elapsed() >= wait);
    assert!(started.elapsed() < BOUND, "the wait ended");
    assert!(checks.into_inner() >= 1);
}

/// What is true when the wait begins is found by the check made once
/// subscribed, with no change and no deadline to wake it.
#[test]
fn a_condition_already_met_returns_at_once() {
    let dir = scratch("met");
    assert_eq!(until(&[dir], None, || Ok(Some(7))).unwrap(), Some(7));
}

#[test]
fn a_deadline_already_passed_is_said_so() {
    let dir = scratch("passed");
    let change = Change::watch(&[dir]);
    assert_eq!(change.wait(Some(Instant::now())), Woke::Deadline);
}

/// With nothing there to follow, the wait still ends: by the re-check
/// behind the notices.
#[test]
fn a_path_not_there_leaves_the_slow_recheck() {
    let dir = scratch("absent").join("not-made");
    let change = Change::watch(&[dir]);
    assert_eq!(change.wait(None), Woke::Recheck);
}

/// Reading a file is not a change: a wait that woke for its own reads
/// of the store would never rest.
#[test]
fn reading_is_not_a_change() {
    use notify::event::{AccessKind, AccessMode, CreateKind, ModifyKind};
    assert!(!changes(&EventKind::Access(AccessKind::Open(
        AccessMode::Read
    ))));
    assert!(!changes(&EventKind::Access(AccessKind::Close(
        AccessMode::Read
    ))));
    assert!(changes(&EventKind::Create(CreateKind::File)));
    assert!(changes(&EventKind::Modify(ModifyKind::Any)));
}
