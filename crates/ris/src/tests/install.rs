//! What the catch-up before a person's command says while work runs
//! apart from its command, and which work it counts as running, against
//! a project directory of the test's own.

use std::fs::{self, File};
use std::path::PathBuf;

use super::*;
use crate::work::{self, Kind};

/// A project directory of the test's own, named in its canonical form.
fn scratch(name: &str) -> PathBuf {
    crate::scratch::dir(&format!("install-{name}"))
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

/// A name that is no commit, in a directory that is a repository, fails
/// the stage in words of ris's own, before anything is built or recorded
/// as a failed build.
#[test]
fn a_name_that_is_no_commit_is_said_to_name_none() {
    let root = scratch("no-commit");
    crate::git_apart::repository(|args| crate::git::git(&root, args));
    let cfg = InstallConfig {
        build: "true".into(),
        artifact: "out/ris".into(),
        to: root.join("bin/ris").to_string_lossy().into_owned(),
        dir: Some(root.join("kept").to_string_lossy().into_owned()),
    };
    let why = stage(&root, &cfg, "no-such-commit")
        .unwrap_err()
        .to_string();
    assert!(
        why.starts_with(
            "could not install: `no-such-commit` refers to no commit in this repository"
        ),
        "{why}"
    );
    assert!(!cfg.paths(&root).failed.exists());
    let _ = fs::remove_dir_all(&root);
}

/// The build of the person's `ris` runs outside any sandbox, so it builds
/// with the cargo home of the person's runs, which no seat may write, and
/// not with the one the process has: the built program here is the
/// `CARGO_HOME` the build command was given.
#[test]
fn the_build_is_given_the_cargo_home_no_seat_may_write() {
    let root = scratch("cargo-home");
    let kept = root.with_file_name(format!(
        "{}-kept",
        root.file_name().unwrap().to_string_lossy()
    ));
    let git = |args: &[&str]| {
        crate::git::git(&root, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    };
    crate::git_apart::repository(|args| crate::git::git(&root, args));
    for (key, value) in [
        ("user.name", crate::git_identity::NAME),
        ("user.email", crate::git_identity::EMAIL),
        ("commit.gpgsign", "false"),
    ] {
        git(&["config", key, value]);
    }
    fs::write(root.join("file"), "built from\n").unwrap();
    git(&["add", "--all"]);
    git(&["commit", "-q", "-m", "base"]);
    let cfg = InstallConfig {
        build: "mkdir out && printf %s \"$CARGO_HOME\" > out/ris".into(),
        artifact: "out/ris".into(),
        to: kept.join("bin/ris").to_string_lossy().into_owned(),
        dir: Some(kept.join("install").to_string_lossy().into_owned()),
    };
    let staged = stage(&root, &cfg, "HEAD").unwrap();
    let home = crate::status::after_merge_cargo_home(&root);
    assert_eq!(
        fs::read_to_string(&staged.path).unwrap(),
        home.to_string_lossy()
    );
    assert_ne!(std::env::var_os("CARGO_HOME"), Some(home.clone().into()));
    assert!(crate::runner::protected(&root, &root.join("rules"), &kept).contains(&home));
    // The worktree the build ran in is registered in the repository
    // removed with it.
    let _ = fs::remove_dir_all(&kept);
    let _ = fs::remove_dir_all(&root);
}

/// Only git's silence is a name that is no commit: an error git gave
/// words to is passed on with them, and is not said to be none.
#[test]
fn an_error_git_gave_words_to_is_passed_on() {
    let silent = unresolved("abc", "").to_string();
    assert!(silent.contains("`abc` refers to no commit"), "{silent}");
    let said = unresolved("abc", "fatal: not a git repository").to_string();
    assert!(said.contains("fatal: not a git repository"), "{said}");
    assert!(said.contains("`abc`"), "{said}");
    assert!(!said.contains("refers to no commit"), "{said}");
}
