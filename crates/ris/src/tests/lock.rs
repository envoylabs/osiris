use std::path::{Path, PathBuf};

use super::*;
use crate::until::{until, until_some};

/// The path of a lock file in a directory of the test's own, named in
/// its canonical form.
fn lock_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-lock-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap().join("seat.wait")
}

/// A lock file, as [`lock_path`] places it, and a fresh handle on it.
fn lock_file(name: &str) -> (PathBuf, File) {
    let path = lock_path(name);
    let file = open_lock(&path);
    (path, file)
}

fn open_lock(path: &Path) -> File {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap()
}

/// A probe of a lock never keeps its owner from taking it: the owner
/// that tries while a probe looks is told so (`Probed`), not that
/// another process owns it, and takes it once the probe is done.
#[test]
fn a_probe_of_a_lock_is_not_taken_for_its_owner() {
    let (path, owner) = lock_file("probed");
    // A probe as `owned` makes one, caught in the act.
    let probe = File::open(&path).unwrap();
    probe.lock_shared().unwrap();
    assert_eq!(try_hold(&owner).unwrap(), Hold::Probed);
    assert_eq!(owned(&path), Some(false), "a probe owns nothing");
    drop(probe);
    // The probe let go, the lock is free once nothing else holds a copy
    // of it (`crate::until`).
    until("the owner takes the lock the probe let go", &|| {
        hold(&owner).unwrap()
    });
    assert_eq!(owned(&path), Some(true));
}

/// A lock held by its owner is owned: another owner is refused, and a
/// probe says it is held, as long as the owner lives and no longer.
#[test]
fn a_lock_held_by_its_owner_refuses_another_and_is_seen_by_a_probe() {
    let (path, owner) = lock_file("owned");
    assert_eq!(owned(&path), Some(false));
    assert!(hold(&owner).unwrap());
    let other = open_lock(&path);
    assert_eq!(try_hold(&other).unwrap(), Hold::Owned);
    assert!(!hold(&other).unwrap());
    assert_eq!(owned(&path), Some(true));
    drop(owner);
    until("the lock its owner let go is free", &|| {
        owned(&path) == Some(false)
    });
    until("another takes the lock its owner let go", &|| {
        hold(&other).unwrap()
    });
}

/// Owning a lock makes its file and names this process in it; a second
/// owner is refused and leaves the file as the first wrote it.
#[test]
fn owning_a_lock_names_the_process_and_refuses_a_second_owner() {
    let path = lock_path("own");
    let first = own(&path).unwrap();
    assert!(first.is_some());
    let named = format!("{}\n", std::process::id());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), named);
    assert_eq!(owned(&path), Some(true));

    std::fs::write(&path, "the first owner's\n").unwrap();
    assert!(own(&path).unwrap().is_none());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "the first owner's\n"
    );
    drop(first);
    let _second = until_some("a second owner takes the lock the first let go", &|| {
        own(&path).unwrap()
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), named);
}

/// A lock its holders take shared is held while any of them holds it,
/// though no process owns it; with no file there is no holder.
#[test]
fn a_lock_held_shared_is_held_and_not_owned() {
    let path = lock_path("held");
    assert!(!held(&path));
    let (first, second) = (open_lock(&path), open_lock(&path));
    assert!(!held(&path));
    first.lock_shared().unwrap();
    second.lock_shared().unwrap();
    assert!(held(&path));
    assert_eq!(owned(&path), Some(false));
    drop(first);
    assert!(held(&path));
    drop(second);
    until("the lock both holders let go is free", &|| !held(&path));
}
