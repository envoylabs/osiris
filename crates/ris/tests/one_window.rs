//! A project has one window on the work: `ris ui` refuses a second
//! window while a process holds the window's lock, and once that
//! process has gone, a ris built without a window says how to build
//! one. Only a process shows these: the lock is held by one process
//! while `ris ui` runs as another. No test opens a window. Who may open
//! one is the commands' and `ris::ui::may_start`'s, tested beside them.

use crate::common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// A project in a directory of the test's own, named in its canonical
/// form.
fn project(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ris-one-window-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let repo = fs::canonicalize(&base).unwrap();
    let out = common::ris(&repo, "person", &["init"]);
    assert!(
        out.status.success(),
        "ris init: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    repo
}

/// The person's `ris <args>` in `repo`.
fn ris(repo: &Path, args: &[&str]) -> Output {
    common::ris(repo, "person", args)
}

/// A project has one window: while a process holds the window's lock,
/// the person's `ris ui` says one is open and starts no second. The
/// test holds the lock itself, as the window's process does, so no
/// window is opened here.
#[test]
fn a_second_window_is_refused_while_the_first_one_s_process_lives() {
    let repo = project("second");
    let p = ris::project::Project::open(&repo).unwrap();
    let lock = ris::ui::lock_file(&p);
    let first = ris::ui::take(&lock).unwrap().expect("no window is open");
    for asked in [&["ui"][..], &["ui", "--view", "map"]] {
        let out = ris(&repo, asked);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(
            said.starts_with("refused: a window on this project is already open"),
            "{said}"
        );
        assert!(said.contains("next: use that one"), "{said}");
    }
    drop(first);
    wait_until_free(&lock);
}

/// Wait until no process holds the lock on `file`. The test closes the
/// holder's file to stand for the window's process ending, which cannot
/// unlock as `ris::lock::let_go` does, so another thread's child can
/// keep the lock held for a moment after it (the tests' one wait,
/// `common::until`, says why).
fn wait_until_free(file: &Path) {
    common::until("the first gone, the window's lock is free", || {
        !ris::ui::held(file)
    });
}

/// Once the first window's process has gone, `ris ui` is no longer
/// refused as a second: nothing was left for the person to clear. In a
/// ris built without a window that is as far as it gets: it says so,
/// and how to build one. (With the window feature on, the person's
/// `ris ui` then opens a window, which no test does.)
#[cfg(not(feature = "window"))]
#[test]
fn with_the_first_gone_a_window_is_allowed_and_without_one_built_says_how_to_build_it() {
    let repo = project("gone");
    let p = ris::project::Project::open(&repo).unwrap();
    let lock = ris::ui::lock_file(&p);
    drop(ris::ui::take(&lock).unwrap());
    wait_until_free(&lock);
    let out = ris(&repo, &["ui"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(!said.contains("already open"), "{said}");
    assert!(said.contains("built without a window"), "{said}");
    assert!(said.contains("--features window"), "{said}");
    assert!(said.contains("`ris summary`"), "{said}");
}
