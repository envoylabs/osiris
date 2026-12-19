use std::path::{Path, PathBuf};

use super::*;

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
    let_go(probe).unwrap();
    assert!(hold(&owner).unwrap());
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
    let_go(owner).unwrap();
    assert_eq!(owned(&path), Some(false));
    assert!(hold(&other).unwrap());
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
    let_go(first.unwrap()).unwrap();
    assert!(own(&path).unwrap().is_some());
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
    let_go(first).unwrap();
    assert!(held(&path));
    let_go(second).unwrap();
    assert!(!held(&path));
}

/// A lock let go of is free at once, though another thread is starting
/// child processes all the while. Each child holds a copy of every open
/// file from its start until it runs its own program, so a lock that
/// was only closed is found held now and then for that long. Measured
/// when this was written, over 20000 rounds of taking a lock, closing
/// its file and probing: about 600 found it held while another thread
/// started children, none with no child being started, and none where
/// the lock was unlocked before its file was closed. The probe lets go
/// of its own hold in the same way, or the next round here would find
/// the lock owned. The children are this test program itself, asked
/// for its help, so that no tool of the system is needed.
#[test]
fn a_lock_let_go_of_is_free_though_a_child_is_being_started() {
    let path = lock_path("let-go");
    let program = std::env::current_exe().unwrap();
    let starting = std::thread::spawn(move || {
        (0..CHILDREN).for_each(|_| {
            std::process::Command::new(&program)
                .arg("--help")
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
        })
    });
    let rounds = std::iter::repeat(())
        .take_while(|()| !starting.is_finished())
        .map(|()| {
            let file = open_lock(&path);
            assert!(hold(&file).unwrap());
            let_go(file).unwrap();
            held(&path)
        })
        .collect::<Vec<bool>>();
    starting.join().unwrap();
    let found_held = rounds.iter().filter(|held| **held).count();
    assert_eq!(
        found_held,
        0,
        "of {} locks let go of while children were started, {found_held} were still held",
        rounds.len()
    );
}

/// How many child processes the test of letting go starts, one after
/// another, while it takes and lets go of its lock.
const CHILDREN: usize = 200;
